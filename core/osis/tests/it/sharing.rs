#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! Sharing across nodes in process, commits carried by hand (notes/api.md Roles).

use crate::common::TestReads as _;
use osis::internals::Internals as _;
use crate::common;
use common::*;
use osis::{RoleOpts, Error, Role};

/// How many commits `db` holds: a call that writes nothing leaves it.
fn commits(db: &osis::Osis) -> usize {
    db.engine(|e| e.commit_ids().len())
}

/// Alice, and Bob whose current keys she holds (`deliver`): Alice can grant him.
fn alice_knows_bob() -> (osis::Osis, osis::Osis) {
    let (alice, bob) = (db(1), db(2));
    deliver(&bob, &alice);
    (alice, bob)
}

// notes/api.md Roles: `set_role` to the present grant writes nothing; it raises, lowers, and with `None` revokes,
// after which another revoke writes nothing. Observed at the granting node.
#[test]
fn set_role_writes_only_changes() {
    let (alice, bob) = alice_knows_bob();
    let b = bob.actor();
    let g = alice.commit_with(|w| w.create_held()).unwrap();
    let role = |db: &osis::Osis| db.grants(g).unwrap().get(&b).map(|x| x.role);
    alice.set_role(g, b, crate::common::full(Role::Write), Default::default()).unwrap();
    let n = commits(&alice);
    alice.set_role(g, b, crate::common::full(Role::Write), RoleOpts::default()).unwrap();
    assert_eq!(commits(&alice), n, "the same role writes nothing");
    alice.set_role(g, b, crate::common::full(Role::Admin), Default::default()).unwrap();
    assert_eq!(role(&alice), Some(Role::Admin));
    alice.set_role(g, b, crate::common::full(Role::Read), RoleOpts::default()).unwrap();
    assert_eq!(role(&alice), Some(Role::Read));
    assert!(matches!(alice.set_role(g, b, crate::common::full(Role::Write), RoleOpts { keep_copy: Some(true), ..Default::default() }), Err(Error::Invalid(_))), "retain with a role");
    alice.set_role(g, b, None, RoleOpts::default()).unwrap();
    assert_eq!(role(&alice), None);
    let n = commits(&alice);
    alice.set_role(g, b, None, RoleOpts::default()).unwrap();
    assert_eq!(commits(&alice), n, "no role, nothing to revoke");
    let may = |may_grant| Some(osis::Grant { role: Role::Write, may_grant, history: true });
    for m in [true, false] {
        alice.set_role(g, b, may(m), RoleOpts::default()).unwrap();
        assert_eq!(alice.grants(g).unwrap()[&b].may_grant, m);
    }
}

// spec/keys.md §13 Retain: only a grant at read or above retains, so revoking a sync
// actor (a relay, `chat relay`) is a plain revoke, whatever it or the thing's default says.
#[test]
fn a_sync_actor_is_revoked_whatever_retain_says() {
    let (alice, bob) = alice_knows_bob();
    let b = bob.actor();
    let g = alice.commit_with(|w| w.create_held()).unwrap();
    alice.set_retain_copies_default(g, true).unwrap();
    for keep_copy in [None, Some(true)] {
        alice.set_role(g, b, crate::common::full(Role::Sync), Default::default()).unwrap();
        alice.set_role(g, b, None, RoleOpts { keep_copy, ..Default::default() }).unwrap();
        assert!(!alice.grants(g).unwrap().contains_key(&b), "revoked ({keep_copy:?})");
    }
}

// notes/api.md Roles (`leave`): leaving while holding no role there writes nothing; this node,
// an admin of the target, leaving for another actor is `Invalid` (that is `set_role`'s) and
// writes nothing; an actor's own leave ends its role at once, and a link it made goes on, no longer listed by it.
#[test]
fn leave_ends_only_own_ways_and_refuses_before_writing() {
    let (alice, bob) = alice_knows_bob();
    let g = alice.commit_with(|w| w.create_held()).unwrap();
    let (_, org) = thing_and_actor(&alice);
    let n = commits(&alice);
    alice.set_role(g, org, None, RoleOpts::default()).unwrap();
    assert_eq!(commits(&alice), n, "no role held: nothing written");
    // bob's thing, alice an admin of it who makes a link: her leave ends her role only
    deliver(&alice, &bob);
    let t = bob.commit_with(|w| w.create_held()).unwrap();
    bob.set_role(t, alice.actor(), crate::common::full(Role::Admin), Default::default()).unwrap();
    { let mut w = alice.write(); w.at(alice.node_root(), osis::core::HOLDS).add(&osis::Strong(t)).unwrap(); w.commit().unwrap(); }
    crate::common::told(&bob, &alice, t);
    deliver(&bob, &alice);
    let n = commits(&alice);
    assert!(matches!(bob.set_role(alice.node_root(), alice.actor(), None, RoleOpts::default()), Err(Error::UnknownThing(_))));
    assert_eq!(commits(&alice), n, "refused before anything is written");
    alice.make_link(t, Role::Read, alice.node_root(), Default::default()).unwrap();
    assert_eq!(alice.role(t).unwrap(), Some(Role::Admin));
    let l = alice.links_of(t).unwrap()[0].actor().unwrap();
    alice.set_role(t, alice.actor(), None, RoleOpts::default()).unwrap();
    assert_eq!(alice.role(t).unwrap(), None, "no role is left");
    deliver(&alice, &bob);
    let on = bob.grants(t).unwrap();
    assert!(!on.contains_key(&alice.actor()) && on.contains_key(&l), "a leave ends no link");
}

// promise: fork-switchable
// spec/validity.md §5.1 (Trust set: a node's side is its own), notes/api.md Forks: two admins
// revoke each other, neither having seen the other's revoke; a third node takes the side of the
// revoke it held first, is told, lists the fork and can switch; each party stands with
// itself. A fork's id reads back from its text; a side of
// another kind is `Invalid`.
#[test]
fn forks_listed_told_and_chosen() {
    let ahead = crate::common::clock();
    let (a, c) = (db(1), db(3));
    let b = osis::internals::create(crate::common::cfg(2, osis::internals::MemStore::new(), &ahead)).unwrap();
    deliver(&b, &a);
    deliver(&c, &a);
    let g = a.commit_with(|w| w.create_held()).unwrap();
    a.set_role(g, b.actor(), crate::common::full(Role::Admin), Default::default()).unwrap();
    a.set_role(g, c.actor(), crate::common::full(Role::Read), Default::default()).unwrap();
    // each writes only what it holds
    { let mut w = b.write(); w.at(b.node_root(), osis::core::HOLDS).add(&osis::Strong(g)).unwrap(); w.commit().unwrap(); }
    { let mut w = c.write(); w.at(c.node_root(), osis::core::HOLDS).add(&osis::Strong(g)).unwrap(); w.commit().unwrap(); }
    deliver(&a, &b);
    deliver(&a, &c);
    crate::common::told(&a, &b, g);
    crate::common::told(&a, &c, g);
    // the later of the two, held first (spec/validity.md §5.1)
    ahead.advance(1_000);
    b.set_role(g, a.actor(), None, RoleOpts::default()).unwrap();
    a.set_role(g, b.actor(), None, RoleOpts::default()).unwrap();
    deliver(&b, &c);
    deliver(&a, &c);
    deliver(&a, &b);
    deliver(&b, &a);
    c.settle().unwrap();
    let holds = |db: &osis::Osis, x: osis::ActorId| db.grants(g).unwrap().contains_key(&x);
    assert!(!holds(&c, a.actor()) && holds(&c, b.actor()), "b's revoke was here first");
    // what makes it, and who would hold a role by each
    let of = |listed: &[Vec<osis::Taking>], x: &osis::Osis| listed[0].iter().find(|f| f.author == x.actor()).cloned().unwrap();
    let (listed, left) = c.forks().unwrap();
    assert_eq!((listed.len(), listed[0].len(), left), (1, 2, 0), "{listed:?}");
    let (by_a, by_b) = (of(&listed, &a), of(&listed, &b));
    assert_eq!((by_a.thing, by_a.from, by_a.stands), (Some(g), Some(b.actor()), false));
    assert_eq!((by_b.thing, by_b.from, by_b.stands), (Some(g), Some(a.actor()), true));
    let would = |f: &osis::Taking, x: &osis::Osis| f.roles.contains(&(x.actor(), Role::Admin));
    assert!(would(&by_a, &a) && !would(&by_a, &b) && would(&by_b, &b) && !would(&by_b, &a));
    // it asks nothing, so it tells nothing
    assert!(!crate::common::notified(&c).iter().any(|(k, _)| k.kind == osis::core::NotificationKind::Fork));
    assert!(matches!(c.choose_side(&osis::Taking { from: Some(c.actor()), ..by_a.clone() }), Err(osis::Error::Invalid(_))), "no revoke of c");
    for (take, x, y) in [(&by_a, &a, &b), (&by_b, &b, &a)] {
        c.choose_side(take).unwrap();
        assert!(holds(&c, x.actor()) && !holds(&c, y.actor()));
        let (now, _) = c.forks().unwrap();
        assert!(of(&now, x).stands && !of(&now, y).stands);
    }
    assert!(holds(&a, a.actor()) && !holds(&a, b.actor()), "each party stands with itself");
    assert!(holds(&b, b.actor()) && !holds(&b, a.actor()));
}

// spec/validity.md §5.4: three admins revoke each other in a ring, so whoever hears it has no side. Until it takes one, all
// it asks of the thing fails as pending, and nothing the thing refers to is told.
#[test]
fn a_thing_pending_on_a_fork_is_not_read() {
    let all = [db(1), db(2), db(3), db(4)];
    let [a, b, d, c] = &all;
    mesh(&all.iter().collect::<Vec<_>>());
    let (g, to) = a.commit_with(|w| Ok((w.create_held()?, w.create_held()?))).unwrap();
    { let mut w = a.write(); w.at(g, osis::core::HOLDS).add(&osis::Strong(to)).unwrap(); w.at(g, untyped("t:x.0")).set(&s("on g")).unwrap(); w.commit().unwrap(); }
    for (x, role) in [(b, Role::Admin), (d, Role::Admin), (c, Role::Read)] {
        a.set_role(g, x.actor(), crate::common::full(role), Default::default()).unwrap();
        let mut w = x.write();
        w.at(x.node_root(), osis::core::HOLDS).add(&osis::Strong(g)).unwrap();
        w.commit().unwrap();
        deliver(a, x);
        crate::common::told(a, x, g);
    }
    mesh(&all.iter().collect::<Vec<_>>());
    let scope = osis::Scope::Thing(g);
    let asks: [(&str, &dyn Fn() -> osis::Result<bool>); 6] = [
        ("get", &|| Ok(c.at(g, untyped("t:x.0")).get()?.is_some())),
        ("aspects", &|| Ok(!c.aspects(g)?.is_empty())),
        ("role_on", &|| Ok(c.role(g)?.is_some())),
        ("grants", &|| Ok(!c.grants(g)?.is_empty())),
        ("actors", &|| c.actors(g).map(|_| true)),
        ("history", &|| c.history(&scope, osis::Start::Newest, usize::MAX).map(|_| true)),
    ];
    let links = || c.backlinks(to, None, None, usize::MAX).unwrap().items.iter().any(|l| l.thing == g);
    asks.iter().for_each(|(name, ask)| assert!(ask().unwrap(), "{name}"));
    assert!(links());
    for (x, y) in [(a, b), (b, d), (d, a)] {
        x.set_role(g, y.actor(), None, RoleOpts::default()).unwrap();
    }
    [a, b, d].iter().for_each(|x| deliver(x, c));
    c.settle().unwrap();
    for (name, ask) in &asks {
        assert!(matches!(ask(), Err(osis::Error::Pending(tid)) if tid == g), "{name}: {:?}", ask());
    }
    assert!(!links());
    let (forks, _) = c.forks().unwrap();
    c.choose_side(&forks[0][0]).unwrap();
    asks.iter().for_each(|(name, ask)| assert!(ask().unwrap(), "{name}"));
    assert!(links());
}

// spec/keys.md §2 Derived keys: things minted with G's actor derive their keys from its, so
// minting rotates nothing of G, and a thing nobody shared stores nothing for keys: no role commit
// and no `keys.0` or `secrets.0` from n mints to 10n.
#[test]
fn minting_under_a_thing_rotates_it_not() {
    use osis::internals::schema::core_types as ct;
    let (alice, bob) = (db(1), db(2));
    mesh(&[&alice, &bob]);
    let (g, as_g) = thing_and_actor(&alice);
    // G shared: a key of its own
    alice.set_role(g, bob.actor(), crate::common::full(Role::Read), Default::default()).unwrap();
    let roles = |db: &osis::Osis| db.engine(|e| e.commit_ids()).into_iter().filter(|id| db.engine(|e| e.header(id)).is_some_and(|h| h.kind.is_role())).count();
    let before = roles(&alice);
    let mint = |n: usize| (0..n).map(|_| alice.commit_with(|w| { let t = w.create_held_with_admin(as_g)?; w.at(t, untyped("t:x.0")).set(&s("v"))?; Ok(t) }).unwrap()).collect::<Vec<_>>();
    let keyless = |ts: &[osis::Tid]| ts.iter().all(|t| alice.engine(|e| e.get_typed(t, &ct::KEYS).unwrap().is_none() && e.get_typed(t, &ct::SECRETS).unwrap().is_none()));
    let n = mint(3);
    assert_eq!(roles(&alice), before, "no role commit for a mint");
    assert!(keyless(&n), "nothing stored for keys");
    let n10 = mint(30);
    assert_eq!(roles(&alice), before, "no role commit per mint");
    assert!(keyless(&n10), "nothing stored for keys at 10n");
}

/// Carries every node's commits to every other, then settles each.
fn mesh(dbs: &[&osis::Osis]) {
    for (i, from) in dbs.iter().enumerate() {
        for (j, to) in dbs.iter().enumerate() {
            if i != j {
                deliver(from, to);
            }
        }
    }
    for d in dbs {
        d.settle().unwrap();
    }
}

// spec/actors.md, Opaque: Carol reads G, which organization M (Bob's, Alice a writer of it too) writes. She sees M's actor
// on G and who that is nowhere: M reads as a thing her node does not know. Once Carol reads M her watch on M's grants hears its
// grants, and hears it hidden once she reads it no more.
#[test]
fn a_reader_of_what_an_org_writes_sees_only_its_actor() {
    let (alice, bob, carol, dave) = (db(1), db(2), db(3), db(4));
    let all = [&alice, &bob, &carol, &dave];
    mesh(&all);
    let (m, as_m) = thing_and_actor(&bob);
    bob.set_role(m, alice.actor(), crate::common::full(Role::Write), Default::default()).unwrap();
    takes_up(&bob, &alice, m);
    mesh(&all);
    let g = alice.commit_with(|w| { let g = w.create_held()?; keep_all(w, g); Ok(g) }).unwrap();
    alice.set_role(g, as_m, crate::common::full(Role::Write), Default::default()).unwrap();
    alice.set_role(g, carol.actor(), crate::common::full(Role::Read), Default::default()).unwrap();
    takes_up(&alice, &carol, g);
    takes_up(&alice, &bob, g);
    mesh(&all);
    let c = { let mut w = bob.write(); w.at(g, untyped("t:x.0")).set(&s("bob's")).unwrap(); w.commit().unwrap().unwrap() };
    mesh(&all);
    assert!(carol.grants(g).unwrap().contains_key(&as_m), "G's grants show to its reader");
    let of = |db: &osis::Osis| db.history(&osis::Scope::Thing(g), osis::Start::Newest, usize::MAX).unwrap().items.into_iter().find(|x| x.id == c).unwrap();
    assert_eq!((of(&carol).author, of(&carol).behind), (as_m, vec![]));
    assert_eq!((of(&alice).author, of(&alice).behind), (as_m, vec![bob.actor()]), "who is behind it knows who wrote");
    assert!(carol.grants(m).unwrap().is_empty() && carol.actors(m).unwrap().is_empty());
    let roles = || carol.at(m, crate::common::untyped("roles.0")).get().unwrap();
    assert_eq!(roles(), None, "nor M's `roles.0`");
    let (_w, rx) = follow(&carol, move |r| r.at(m, osis::core::GRANTS).get().unwrap().unwrap_or_default());
    bob.set_role(m, carol.actor(), crate::common::full(Role::Read), Default::default()).unwrap();
    takes_up(&bob, &carol, m);
    mesh(&all);
    assert_eq!(carol.role(m).unwrap(), Some(Role::Read));
    assert!(carol.actors(m).unwrap().contains(&as_m), "and M's actor to its reader");
    assert!(roles().is_some(), "M's `roles.0` too");
    let mut now = Default::default();
    let mut last = || { carol.settle().unwrap(); now = rx.try_iter().last().unwrap_or(std::mem::take(&mut now)); Some(now.clone()) };
    assert!(last().is_some_and(|g| g.contains_key(&alice.actor())), "her watch heard it: {:?}", last());
    bob.set_role(m, carol.actor(), None, RoleOpts::default()).unwrap();
    mesh(&all);
    assert_eq!(carol.role(m).unwrap(), None);
    assert!(carol.grants(m).unwrap().is_empty(), "no grants of M");
    assert_eq!(roles(), None, "nor its `roles.0`");
    assert!(last().is_some_and(|g| g.is_empty()), "her watch heard it hidden: {:?}", last());
}

// notes/api.md (Roles, The last admin): the last admin's
// revoke, lowering or leave is `LeavesNoAdmin`, naming the thing, and changes nothing;
// the same call with `leave_adminless` goes through, and the thing then has no admin.
#[test]
fn the_last_admin_is_refused_unless_meant() {
    let alice = db(1);
    let mut w = alice.write();
    let t = w.create_held().unwrap();
    w.commit().unwrap();
    // the thing's one admin: the account it was minted with
    let me = crate::common::me(&alice);
    let no_admin = |r: osis::Result<()>| matches!(r, Err(Error::LeavesNoAdmin(tid)) if tid == t);
    assert!(no_admin(alice.set_role(t, me, None, RoleOpts::default())), "a revoke");
    assert!(no_admin(alice.set_role(t, me, crate::common::full(Role::Write), RoleOpts::default())), "a lowering");
    assert_eq!(alice.role(t).unwrap(), Some(Role::Admin), "nothing changed");
    alice.set_role(t, me, None, RoleOpts { leave_adminless: true, ..Default::default() }).unwrap();
    assert_eq!(alice.role(t).unwrap(), None);
    assert!(alice.grants(t).unwrap().values().all(|g| g.role != Role::Admin), "no admin");
}

/// `from` grants `to` `role` on `t`, and `to` holds `t`.
fn given(from: &osis::Osis, to: &osis::Osis, t: osis::Tid, role: Role) {
    from.set_role(t, to.actor(), crate::common::full(role), Default::default()).unwrap();
    { let mut w = to.write(); w.at(to.node_root(), osis::core::HOLDS).add(&osis::Strong(t)).unwrap(); w.commit().unwrap(); }
    crate::common::told(from, to, t);
    deliver(from, to);
}

// notes/api-design.md: what a node is not shown is no "nothing to do". A node keeping a thing in a blind store
// is shown no grants, yet its leave ends its role; taking a role away on a thing it does not know or
// may not change is refused.
#[test]
fn a_role_change_where_no_grants_are_shown_does_not_pass_as_done() {
    let (alice, bob) = alice_knows_bob();
    let (g, x) = alice.commit_with(|w| Ok((w.create_held()?, w.create_held()?))).unwrap();
    assert!(matches!(bob.set_role(x, alice.actor(), None, RoleOpts::default()), Err(Error::UnknownThing(tid)) if tid == x));
    assert!(matches!(bob.set_role(x, bob.actor(), None, RoleOpts::default()), Err(Error::UnknownThing(tid)) if tid == x));
    given(&alice, &bob, g, Role::Sync);
    assert_eq!(bob.role(g).unwrap(), Some(Role::Sync));
    assert!(bob.grants(g).unwrap().is_empty(), "shown no grants");
    assert!(matches!(bob.set_role(g, alice.actor(), None, RoleOpts::default()), Err(Error::Permission { thing: tid, needs: Role::Admin }) if tid == g));
    bob.set_role(g, bob.actor(), None, RoleOpts::default()).unwrap();
    assert_eq!(bob.role(g).unwrap(), None);
    deliver(&bob, &alice);
    assert!(!alice.grants(g).unwrap().contains_key(&bob.actor()), "left");
}

// `links` lists what works, each as it was made: an admin of the target lowers or revokes the link there like any actor.
#[test]
fn a_link_is_listed_while_it_gives_a_role() {
    let (alice, _, _) = shared();
    let g = alice.commit_with(|w| w.create_held()).unwrap();
    let opts = osis::LinkOpts { until: Some(osis::Time(crate::common::T0 + 60_000)), single_use: true };
    let made = alice.make_link(g, Role::Write, crate::common::home(&alice), opts).unwrap();
    let k = made.actor().unwrap();
    let gives = || alice.grants(g).unwrap()[&k].role;
    let listed = alice.links().unwrap().remove(0);
    assert_eq!((&listed, listed.target(), listed.opts(), gives()), (&made, g, opts, Role::Write));
    alice.set_role(g, k, crate::common::full(Role::Read), RoleOpts::default()).unwrap();
    assert_eq!((alice.links().unwrap(), gives()), (vec![made], Role::Read));
    alice.set_role(g, k, None, RoleOpts::default()).unwrap();
    assert!(alice.links().unwrap().is_empty(), "it gives nothing");
}

/// Alice's Org with Bob and Carol its admins, and Doc, which Org administers and Alice does not hold: Bob let Dave write it.
struct Office {
    alice: osis::Osis,
    bob: osis::Osis,
    carol: osis::Osis,
    dave: osis::Osis,
    org: osis::Tid,
    /// Org's actor.
    as_org: osis::ActorId,
    doc: osis::Tid,
    clock: std::sync::Arc<osis::internals::ManualClock>,
}

fn takes_up(from: &osis::Osis, to: &osis::Osis, t: osis::Tid) {
    let mut w = to.write();
    w.at(to.node_root(), osis::core::HOLDS).add(&osis::Strong(t)).unwrap();
    w.commit().unwrap();
    crate::common::told(from, to, t);
}

fn office() -> Office {
    let clock = crate::common::clock();
    let [alice, bob, carol, dave] = [1, 2, 3, 4].map(|i| osis::internals::create(crate::common::cfg(i, osis::internals::MemStore::new(), &clock)).unwrap());
    mesh(&[&alice, &bob, &carol, &dave]);
    let (org, as_org) = thing_and_actor(&alice);
    for x in [&bob, &carol] {
        alice.set_role(org, x.actor(), crate::common::full(Role::Admin), Default::default()).unwrap();
        takes_up(&alice, x, org);
        deliver(&alice, x);
    }
    let doc = bob.commit_with(|w| { let d = w.create(as_org, None)?; w.at(bob.node_root(), osis::core::HOLDS).add(&osis::Strong(d))?; Ok(d) }).unwrap();
    bob.set_role(doc, dave.actor(), crate::common::full(Role::Write), Default::default()).unwrap();
    takes_up(&bob, &carol, doc);
    takes_up(&bob, &dave, doc);
    deliver(&bob, &carol);
    deliver(&bob, &dave);
    Office { alice, bob, carol, dave, org, as_org, doc, clock }
}

fn note(db: &osis::Osis, t: osis::Tid) -> Option<osis::Value> {
    db.at(t, untyped("t:x.0")).get().unwrap()
}

// spec/actors.md, Had in time stays: Alice revokes Bob from Org and does not hold Doc, where he had let Dave in as Org.
// Org's keys change and its role on Doc does not, so Dave stays in with what he wrote. Whom Bob lets in from then on with the
// keys he had, Doc's others take from nobody.
#[test]
fn whom_a_revoked_admin_let_in_in_time_stays() {
    let Office { alice, bob, carol, dave, org, doc, clock, .. } = office();
    { let mut w = dave.write(); w.at(doc, untyped("t:x.0")).set(&s("dave's")).unwrap(); w.commit().unwrap(); }
    deliver(&dave, &carol);
    let erin = db(5);
    mesh(&[&bob, &erin]);
    clock.advance(1_000);
    alice.set_role(org, bob.actor(), None, RoleOpts::default()).unwrap();
    assert!(alice.grants(doc).unwrap().is_empty(), "alice does not hold it");
    deliver(&alice, &dave);
    deliver(&alice, &carol);
    clock.advance(1_000);
    // he has not heard
    bob.set_role(doc, erin.actor(), crate::common::full(Role::Read), Default::default()).unwrap();
    deliver(&bob, &carol);
    deliver(&bob, &dave);
    for x in [&carol, &dave] {
        let role = |a: osis::ActorId| x.grants(doc).unwrap().get(&a).map(|g| g.role);
        assert_eq!((role(dave.actor()), role(erin.actor())), (Some(Role::Write), None));
        assert_eq!(note(x, doc), Some(s("dave's")));
    }
    assert!(!carol.grants(org).unwrap().contains_key(&bob.actor()));
}

// spec/validity.md §1.7: Carol revoked Bob, naming whom he had let in, and Alice revokes Carol. Alice's list names that grant too,
// as Carol's word for it falls with her, so nobody needs to vouch.
#[test]
fn a_revokes_list_names_what_the_lists_it_names_keep() {
    let clock = crate::common::clock();
    let [alice, bob, carol, dave] = [1, 2, 3, 4].map(|i| osis::internals::create(crate::common::cfg(i, osis::internals::MemStore::new(), &clock)).unwrap());
    mesh(&[&alice, &bob, &carol, &dave]);
    let t = alice.commit_with(|w| w.create_held()).unwrap();
    for x in [&bob, &carol] {
        alice.set_role(t, x.actor(), crate::common::full(Role::Admin), Default::default()).unwrap();
        takes_up(&alice, x, t);
        deliver(&alice, x);
    }
    bob.set_role(t, dave.actor(), crate::common::full(Role::Write), Default::default()).unwrap();
    for (from, to, out) in [(&bob, &carol, &bob), (&carol, &alice, &carol)] {
        deliver(from, to);
        clock.advance(1_000);
        to.set_role(t, out.actor(), None, RoleOpts::default()).unwrap();
    }
    assert!(alice.grants(t).unwrap().contains_key(&dave.actor()));
    let vouched = alice.engine(|e| e.commit_ids().iter().any(|c| e.header(c).unwrap().aspects.iter().any(|a| a.ak.as_str() == "vouches.0")));
    assert!(!vouched);
}

// spec/validity.md §1.5, 3, §1.8 Giving way: A revoked B, B revoked D and D revoked A, and C, who hears them all, has no side: the
// thing is pending there. B gives way: B is out at every node, B's revoke of D falls and D's of A stands, and nobody is asked.
#[test]
fn one_who_gives_way_ends_the_fork_for_everybody() {
    let clock = crate::common::clock();
    let [a, b, c, d] = [1, 2, 3, 4].map(|i| osis::internals::create(crate::common::cfg(i, osis::internals::MemStore::new(), &clock)).unwrap());
    mesh(&[&a, &b, &c, &d]);
    let g = a.commit_with(|w| w.create_held()).unwrap();
    for (x, role) in [(&b, Role::Admin), (&c, Role::Read)] {
        a.set_role(g, x.actor(), crate::common::full(role), Default::default()).unwrap();
        takes_up(&a, x, g);
        deliver(&a, x);
    }
    // a ring of three leaves whoever hears it with no side
    a.set_role(g, d.actor(), crate::common::full(Role::Admin), Default::default()).unwrap();
    takes_up(&a, &d, g);
    [&b, &c, &d].iter().for_each(|x| deliver(&a, x));
    clock.advance(1_000);
    for (x, y) in [(&a, &b), (&b, &d), (&d, &a)] {
        x.set_role(g, y.actor(), None, RoleOpts::default()).unwrap();
    }
    [&a, &b, &d].iter().for_each(|x| deliver(x, &c));
    c.settle().unwrap();
    assert!(matches!(c.grants(g), Err(Error::Pending(_))));
    deliver(&d, &b);
    deliver(&a, &b);
    let (forks, _) = b.forks().unwrap();
    let of_b = forks.iter().flatten().find(|t| t.from == Some(b.actor())).unwrap().clone();
    b.choose_side(&of_b).unwrap();
    deliver(&b, &c);
    c.settle().unwrap();
    let who = |db: &osis::Osis| [&a, &b, &d].map(|x| db.grants(g).unwrap().contains_key(&x.actor()));
    assert_eq!(c.forks().unwrap().0.len(), 0);
    assert_eq!(who(&c), [false, false, true], "b's revoke of d fell, so d's of a stands");
    { let mut w = d.write(); w.at(g, untyped("t:x.0")).set(&s("d's")).unwrap(); w.commit().unwrap(); }
    deliver(&d, &c);
    assert_eq!(note(&c, g), Some(s("d's")));
}

/// `office`, where Bob has made Frank an admin of Doc, all hearing it, and then revokes him `after` ms.
fn office_with_frank(after: u64) -> (Office, osis::Osis) {
    let o = office();
    let frank = osis::internals::create(crate::common::cfg(5, osis::internals::MemStore::new(), &o.clock)).unwrap();
    mesh(&[&o.bob, &frank]);
    o.clock.advance(1_000);
    o.bob.set_role(o.doc, frank.actor(), crate::common::full(Role::Admin), Default::default()).unwrap();
    takes_up(&o.bob, &frank, o.doc);
    [&frank, &o.carol, &o.dave].iter().for_each(|x| deliver(&o.bob, x));
    o.clock.advance(after);
    o.bob.set_role(o.doc, frank.actor(), None, RoleOpts::default()).unwrap();
    (o, frank)
}

/// The revoke of `actor` in a fork `db` lists.
fn revoke_of(db: &osis::Osis, actor: osis::ActorId) -> osis::Taking {
    db.forks().unwrap().0.into_iter().flatten().find(|t| t.from == Some(actor)).unwrap()
}

// spec/validity.md §1.8 Giving way, by a role through Org: Bob revokes Frank by it, and Frank Org. Bob gives way, and Org is out for
// all, also where he revoked Frank in the instant he had let him in.
#[test]
fn one_gives_way_for_the_organization_they_act_by() {
    for after in [1_000, 0] {
        let (Office { bob, carol, dave, as_org: org, doc, .. }, frank) = office_with_frank(after);
        frank.set_role(doc, org, None, RoleOpts::default()).unwrap();
        for (from, to) in [(&bob, &carol), (&bob, &dave), (&frank, &carol), (&frank, &dave), (&frank, &bob)] {
            deliver(from, to);
        }
        let t = revoke_of(&bob, org);
        bob.choose_side(&t).unwrap();
        assert!(!bob.grants(doc).unwrap().contains_key(&org));
        [&carol, &dave].iter().for_each(|x| deliver(&bob, x));
        assert_eq!(carol.role(doc).unwrap(), None);
        let on = dave.grants(doc).unwrap();
        assert_eq!([org, frank.actor()].map(|a| on.contains_key(&a)), [false, true], "{after}");
        assert!(dave.forks().unwrap().0.is_empty());
    }
}

// spec/validity.md §1.8 Giving way: Bob revokes Frank by a role of his own, Carol by Org's, and Frank both Bob and Org. Bob takes
// the revoke of Org, which he administers and did not act by: that is his node's choice alone, and Org keeps its role.
#[test]
fn a_choice_against_ones_organization_takes_it_out_for_nobody_else() {
    let Office { bob, carol, dave, as_org: org, clock, .. } = office();
    let frank = osis::internals::create(crate::common::cfg(5, osis::internals::MemStore::new(), &clock)).unwrap();
    mesh(&[&bob, &frank]);
    let page = bob.commit_with(|w| w.create_held()).unwrap();
    for (a, role) in [(org, Role::Admin), (frank.actor(), Role::Admin), (dave.actor(), Role::Read)] {
        bob.set_role(page, a, crate::common::full(role), Default::default()).unwrap();
    }
    for x in [&frank, &carol, &dave] {
        takes_up(&bob, x, page);
        deliver(&bob, x);
    }
    clock.advance(1_000);
    for x in [&bob, &carol] {
        x.set_role(page, frank.actor(), None, RoleOpts::default()).unwrap();
    }
    for a in [org, bob.actor()] {
        frank.set_role(page, a, None, RoleOpts::default()).unwrap();
    }
    for (from, to) in [(&bob, &dave), (&carol, &dave), (&frank, &dave), (&carol, &bob), (&frank, &bob)] {
        deliver(from, to);
    }
    let t = revoke_of(&bob, org);
    bob.choose_side(&t).unwrap();
    deliver(&bob, &dave);
    assert!(dave.grants(page).unwrap().contains_key(&org));
}

// spec/sync-set.md §1 Settings: a node's caps are the entry of its actor on the thing it keeps its settings on.
#[test]
fn a_nodes_caps_are_its_actors_entry() {
    use osis::internals::core_types as ct;
    let a = db(1);
    let t = a.commit_with(|w| w.create_held()).unwrap();
    a.commit_with(|w| w.at(a.node_root(), ct::SETTINGS).set(&osis::Weak(t))).unwrap();
    let caps = ct::Caps { policy: [("bytes".to_string(), 7.into())].into(), ..Default::default() };
    a.commit_with(|w| w.at(t, ct::CAPS).path(osis::p![a.actor()]).set(&caps)).unwrap();
    assert_eq!(a.engine(|e| e.caps()).unwrap().policy, [("bytes".to_string(), 7)].into());
}

// notes/api-design.md, What is not known is said: ending a link this node knows nothing of says so, and one whose end is held is over.
#[test]
fn a_link_not_known_here_is_not_called_ended() {
    let (a, b) = (db(1), db(2));
    let t = a.commit_with(|w| w.create_held()).unwrap();
    let link = a.make_link(t, Role::Read, a.node_root(), Default::default()).unwrap().actor().unwrap();
    osis::internals::introduced(&a, link, &b, || {
        assert!(b.engine(|e| e.grantable(&link)), "its keys are here");
        assert!(matches!(b.set_role(t, link, None, Default::default()), Err(Error::UnknownThing(_))), "it works still");
    })
    .unwrap();
    a.set_role(t, link, None, Default::default()).unwrap();
    a.set_role(t, link, None, Default::default()).unwrap();
}

/// A node, a thing of a team's that a client of the node reads, and the client's handle.
fn team_thing_read_by_a_client() -> (osis::Osis, osis::Tid, osis::ActorId, osis::Osis) {
    use osis::internals::Internals as _;
    let mut o = cfg(1, osis::internals::MemStore::new(), &clock());
    o.knobs.pump = true;
    let a = osis::internals::create(o).unwrap();
    let (_, team) = thing_and_actor(&a);
    let t = a.commit_with(|w| w.create_held()).unwrap();
    a.set_role(t, team, crate::common::full(Role::Write), Default::default()).unwrap();
    let (client, _) = crate::common::client(&a, a.node_root(), None).unwrap();
    a.set_role(t, client, crate::common::full(Role::Read), Default::default()).unwrap();
    let cl = a.acting_as(client);
    (a, t, team, cl)
}

// notes/client-port.md §3: a client that may write neither of two things is told that, never as whom the node writes each.
#[test]
fn a_clients_refused_write_names_no_actor_of_the_nodes() {
    let (a, t, team, cl) = team_thing_read_by_a_client();
    let u = a.commit_with(|w| w.create_held_with_admin(team)).unwrap();
    a.set_role(u, cl.actor(), crate::common::full(Role::Read), Default::default()).unwrap();
    let r = cl.commit_with(|w| {
        w.at(t, untyped("x:v.0")).set(&osis::Value::Int(1))?;
        w.at(u, untyped("x:v.0")).set(&osis::Value::Int(1))
    });
    assert!(matches!(r, Err(Error::Permission { .. })), "{r:?}");
}

// spec/actors.md §7: a thing may have several actors, as where two admins each made it one. Who has write there acts as each of
// them on what that one alone is granted, and a revoke of one leaves the other its role.
#[test]
fn a_thing_with_two_actors_acts_as_each() {
    let a = osis::internals::create(cfg(1, osis::internals::MemStore::new(), &clock())).unwrap();
    let [team, one, two] = [0; 3].map(|_| a.commit_with(|w| w.create_held()).unwrap());
    let [x, y] = [0; 2].map(|_| a.make_actor(team).unwrap());
    assert_eq!(a.actors(team).unwrap(), [x, y].into());
    for (t, actor) in [(one, x), (two, y)] {
        a.set_role(t, actor, crate::common::full(Role::Write), Default::default()).unwrap();
    }
    let as_actor = |t, actor| a.commit_with(|w| {
        w.act_as(actor);
        w.at(t, untyped("x:v.0")).set(&osis::Value::Int(1))
    });
    for (t, mine, other) in [(one, x, y), (two, y, x)] {
        as_actor(t, mine).unwrap();
        assert!(matches!(as_actor(t, other), Err(Error::Permission { .. })), "the other has no role there");
    }
    a.set_role(one, x, None, Default::default()).unwrap();
    assert!(as_actor(one, x).is_err());
    a.commit_with(|w| {
        w.act_as(y);
        w.at(two, untyped("x:v.0")).set(&osis::Value::Int(2))
    })
    .unwrap();
}

// spec/permissions.md §2.3 May-grant grant: whoever may only grant on grants all it reads, never without history: to hold what came
// before back takes a new key of the thing.
#[test]
fn who_may_only_grant_on_grants_no_role_without_history() {
    let (alice, bob) = alice_knows_bob();
    let t = alice.commit_with(|w| w.create_held()).unwrap();
    given(&alice, &bob, t, Role::Write);
    alice.set_role(t, bob.actor(), Some(osis::Grant { role: Role::Write, may_grant: true, history: true }), Default::default()).unwrap();
    deliver(&alice, &bob);
    let friend = bob.make_actor(bob.commit_with(|w| w.create_held()).unwrap()).unwrap();
    let to = |history| bob.set_role(t, friend, Some(osis::Grant { role: Role::Read, may_grant: false, history }), Default::default());
    assert!(matches!(to(false), Err(Error::Permission { .. })), "{:?}", to(false));
    assert!(!bob.grants(t).unwrap().contains_key(&friend));
    to(true).unwrap();
}
