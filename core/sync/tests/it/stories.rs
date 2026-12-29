//! Whole stories over several nodes, through the product's own steps (spec/sync-opens.md): what those outside an account
//! learn of it, and who gets what while others are away.

use crate::harness::*;
use osis_base::{Role, Tid, Value};
use osis_engine::flows::Lowering;

fn value(w: &mut World, i: usize, t: Tid) -> Option<String> {
    match w.engine(i).get(&t, &history::value_ak()).unwrap() {
        Some(Value::Str(x)) => Some(x.to_string()),
        _ => None,
    }
}

/// Node `i` mints a thing with its account's actor, held from home.
fn mint(w: &mut World, i: usize) -> Tid {
    let k = w.history.things.len();
    play(w, &[Step::New(i)]);
    w.history.things[k].0
}

/// Node `i` gives node `j`'s account `role` on `t` and tells it.
fn share(w: &mut World, i: usize, t: Tid, j: usize, role: Role) {
    let actor = w.node(j).account.unwrap().actor;
    w.told(i, t, actor, &grant(role)).unwrap();
}

fn revoke(w: &mut World, i: usize, t: Tid, actor: osis_base::ActorId) {
    w.write(i, |e| e.lower(&t, &Lowering { actor, new: None, retain: None })).unwrap();
}

/// An account of nodes 0 and 1.
fn account(w: &mut World) {
    w.add_node();
    w.run();
    w.pair(0);
    w.run();
}

// two nodes of one account share its things: what one writes the other reads
#[test]
fn a_paired_node_reads_what_the_account_makes() {
    let mut w = World::new(0);
    account(&mut w);
    let t = mint(&mut w, 0);
    w.set_value(0, t, "one");
    w.run();
    assert_eq!(value(&mut w, 1, t).as_deref(), Some("one"));
    w.set_value(1, t, "two");
    w.run();
    assert_eq!(value(&mut w, 0, t).as_deref(), Some("two"));
}

/// The account of nodes 0 and 1, and node 2 of another, contacts of each other; T, made by node 0 and shared with node 2's
/// account at write; everything any node was sent and holds kept for a search.
fn outsider() -> (World, Tid) {
    let mut w = World::new(0);
    w.record = true;
    w.net.said = Some(Default::default());
    account(&mut w);
    let o = w.add_node();
    let l = w.make_link(0, w.node(0).account.unwrap().profile, Role::Read);
    w.redeem(o, &l);
    w.run();
    let t = mint(&mut w, 0);
    share(&mut w, 0, t, o, Role::Write);
    w.run();
    (w, t)
}

/// What nobody outside the account of nodes 0 and 1 is to find: their nodes' actors, by ID and by key, and the account's
/// thing. (Its home is named by the header of each commit that mints a thing it holds.)
fn inside(w: &mut World) -> Vec<(&'static str, Vec<u8>)> {
    let a = w.node(0).account.unwrap();
    let mut out = vec![("the account", a.thing.as_bytes().to_vec())];
    for (i, [t, k]) in [(0, ["node 0", "key 0"]), (1, ["node 1", "key 1"])] {
        let e = w.engine(i);
        out.extend([(t, e.node_actor().as_bytes().to_vec()), (k, e.identity().key().id().0.to_vec())]);
    }
    out
}

// an outsider shares a thing with an account of two nodes, and learns of neither node nor of the account's own things
#[test]
fn an_outsider_learns_of_nobody_behind_an_actor() {
    let (mut w, t) = outsider();
    for i in 0..3 {
        w.set_value(i, t, &format!("by {i}"));
        w.run();
        for j in 0..3 {
            assert_eq!(value(&mut w, j, t), Some(format!("by {i}")), "node {j}");
        }
    }
    // both nodes met it
    w.advance(60_000);
    let met: std::collections::BTreeSet<usize> = w.links_of(2).into_iter().map(|x| x.1).collect();
    assert_eq!(met, [0, 1].into());
    let names = inside(&mut w);
    let found = w.found(2, &names);
    assert!(found.is_empty(), "{found:?}");
    // the search finds what is there
    let own: Vec<_> = names.iter().map(|x| x.0).collect();
    assert_eq!(w.found(1, &names).into_iter().collect::<Vec<_>>().len(), own.len());
}

// a node is revoked from its account with only the revoker up: it gets and gives nothing more anywhere, and an outsider
// reads on and is reached by who is left
#[test]
fn a_revoked_node_gets_nothing_more_with_the_revoker_alone_up() {
    let (mut w, t) = outsider();
    w.set_value(1, t, "in time");
    w.run();
    w.power_off(1);
    w.power_off(2);
    let (a, gone) = (w.node(0).account.unwrap().thing, w.engine(1).node_actor());
    revoke(&mut w, 0, a, gone);
    w.run();
    w.set_value(0, t, "after");
    w.run();
    w.power_on(2);
    w.run();
    assert_eq!(value(&mut w, 2, t).as_deref(), Some("after"));
    w.expect_lost(1);
    w.expect_fallen(1);
    w.power_on(1);
    w.set_value(1, t, "too late");
    w.advance(120_000);
    w.run();
    for i in [0, 2] {
        assert_eq!(value(&mut w, i, t).as_deref(), Some("after"), "node {i}");
    }
    assert_ne!(value(&mut w, 1, t).as_deref(), Some("after"));
}

// a blind store passes on a write, a revoke and a commit vouched for after it, between nodes never up together
#[test]
fn a_blind_store_carries_a_revoke_and_what_is_vouched_for_after() {
    let mut w = World::new(0);
    let [a, b, s] = [w.add_node(), w.add_node(), w.add_node()];
    for i in [b, s] {
        let l = w.make_link(a, w.node(a).account.unwrap().profile, Role::Read);
        w.redeem(i, &l);
        w.run();
    }
    let l = w.make_link(b, w.node(b).account.unwrap().profile, Role::Read);
    w.redeem(s, &l);
    w.run();
    // `gone` is of b's account, and writes T as its actor
    let gone = w.pair(b);
    w.run();
    let t = mint(&mut w, a);
    share(&mut w, a, t, b, Role::Write);
    share(&mut w, a, t, s, Role::Sync);
    w.run();
    assert_eq!(w.store(s).holding(&osis_blob::Unit::Kept(t)), Some(osis_engine::sync::Holding::Kept));
    // b alone hears the last write of `gone`
    w.power_off(a);
    w.power_off(s);
    w.set_value(gone, t, "in time");
    w.run();
    w.power_off(gone);
    let (acc, root) = (w.node(b).account.unwrap().thing, w.engine(gone).node_actor());
    revoke(&mut w, b, acc, root);
    w.run();
    w.power_on(s);
    w.run();
    w.power_off(b);
    w.power_on(a);
    w.run();
    assert_eq!(value(&mut w, a, t).as_deref(), Some("in time"), "by b's word for it");
    w.set_value(a, t, "an answer");
    w.run();
    w.power_off(a);
    w.power_on(b);
    w.run();
    assert_eq!(value(&mut w, b, t).as_deref(), Some("an answer"));
}

// spec/actors.md §7 Told: a node back after its actor's keys were replaced several times gets the new ones from another node of the
// account; from an outsider alone, which holds what the last succession told, after one
#[test]
fn a_node_back_after_several_successions_acts_again() {
    for (from, successions) in [(0, 2), (3, 1)] {
        let mut w = World::new(0);
        // three nodes stay off for hours, dialed on
        w.cap = crate::harness::WIDE_CAP;
        account(&mut w);
        let (x, o) = (w.pair(0), w.add_node());
        let y = w.pair(0);
        let l = w.make_link(0, w.node(0).account.unwrap().profile, Role::Read);
        w.redeem(o, &l);
        w.run();
        let t = mint(&mut w, 0);
        share(&mut w, 0, t, o, Role::Write);
        w.run();
        w.power_off(1);
        let a = w.node(0).account.unwrap().thing;
        for n in [x, y].into_iter().take(successions) {
            w.expect_lost(n);
            let root = w.engine(n).node_actor();
            revoke(&mut w, 0, a, root);
            w.run();
        }
        w.set_value(0, t, "meanwhile");
        w.run();
        for n in [0, x, y, o].into_iter().filter(|n| *n != from) {
            w.power_off(n);
        }
        w.power_on(1);
        w.run();
        assert_eq!(value(&mut w, 1, t).as_deref(), Some("meanwhile"), "with node {from} up");
        w.set_value(1, t, "back");
        w.run();
        assert_eq!(value(&mut w, from, t).as_deref(), Some("back"), "with node {from} up");
    }
}

// one party of a fork gives way: the other hears it from it, though neither has a role by the other's side any more, and
// lists no fork; also where it is away as that is chosen, and the two share nothing but the thing. Then the party lets go
#[test]
fn a_party_that_gives_way_tells_the_other() {
    for (away, restarts) in [(false, false), (true, false), (true, true)] {
        let mut w = World::new(0);
        w.cap = crate::harness::WIDE_CAP;
        w.add_node();
        w.add_node();
        w.expect(|_, _| true);
        let t = mint(&mut w, 0);
        let l = w.make_link(0, t, Role::Admin);
        w.redeem(1, &l);
        w.run();
        w.partition(0, 1);
        for i in [0, 1] {
            let other = w.node(1 - i).account.unwrap().actor;
            revoke(&mut w, i, t, other);
        }
        w.flush();
        w.heal();
        w.run();
        let listed = |w: &mut World, i: usize| w.engine(i).forks(usize::MAX).0;
        assert_eq!(listed(&mut w, 0).len(), 1);
        let a = w.node(0).account.unwrap().actor;
        if away {
            w.power_off(0);
        }
        let theirs = listed(&mut w, 1)[0].iter().find(|d| d.actor != Some(a)).unwrap().clone();
        w.write(1, |e| e.choose(theirs.commit, theirs.actor)).unwrap();
        w.run();
        if away {
            assert!(!w.engine(1).waiting_revokes().is_empty(), "kept for the other");
            if restarts {
                w.power_off(1);
                w.power_on(1);
                w.run();
            }
            w.power_on(0);
            w.run();
        }
        let of = (away, restarts);
        assert!(listed(&mut w, 0).is_empty(), "{of:?}: {:?}", listed(&mut w, 0));
        assert!(w.engine(1).waiting_revokes().is_empty(), "{of:?}: out");
        assert_eq!(w.store(1).holding(&osis_blob::Unit::Thing(t)), None, "{of:?}: let go");
    }
}

// two admins of a thing revoke each other while apart: once they meet each has the other's revoke, with nobody else up
#[test]
fn two_that_revoke_each_other_apart_hear_of_it_from_each_other() {
    let mut w = contacts();
    let t = mint(&mut w, 0);
    share(&mut w, 0, t, 1, Role::Admin);
    w.run();
    hold(&mut w, 1, t);
    w.run();
    w.partition(0, 1);
    for i in [0, 1] {
        w.expect(|_, _| true);
        let other = w.node(1 - i).account.unwrap().actor;
        revoke(&mut w, i, t, other);
    }
    w.flush();
    w.heal();
    w.run();
    let [a, b] = [0, 1].map(|i| w.engine(i).commit_ids().into_iter().filter(|c| w.engine(i).header(c).is_some_and(|h| h.kind.is_role() && h.things().contains(&t))).collect::<std::collections::BTreeSet<_>>());
    assert_eq!(a, b);
}

// spec/sync-status.md §3 `wait_synced` on all: with everybody up it ends, for one that joined a thing by a link too: the key
// units of its own actors, which nobody else need hold, hold it up for nothing
#[test]
fn a_wait_for_all_ends_where_one_joined_something() {
    use osis_sync::types::{Scope, Waiting};
    let mut w = World::new(0);
    w.add_node();
    w.add_node();
    let bare = w.add_bare_node();
    let t = mint(&mut w, 0);
    for i in [1, bare] {
        let l = w.make_link(0, t, Role::Write);
        w.redeem(i, &l);
    }
    w.run();
    for i in 0..3 {
        assert_eq!(w.wait(i, Scope::All), Waiting::Done, "node {i}");
    }
    w.power_off(0);
    w.set_value(1, t, "alone");
    w.run();
    assert_eq!(w.wait(1, Scope::All), Waiting::Pending, "control: a write that nobody else has");
}
