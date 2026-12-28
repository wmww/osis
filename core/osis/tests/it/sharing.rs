#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! Sharing across nodes in process, commits carried by hand (notes/api.md Sharing and roles).

use osis::internals::Internals as _;
use crate::common;
use common::*;
use osis::{SetRoleOpts, Error, Role};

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

// notes/api.md Sharing and roles: `grant` adds and raises, never lowers (`Invalid`, nothing
// written); `set_role` to the present role writes nothing, lowers, and with `None` removes,
// after which another removal writes nothing. Observed at the granting node.
#[test]
fn grant_never_lowers_and_set_role_writes_only_changes() {
    let (alice, bob) = alice_knows_bob();
    let b = bob.author();
    let g = alice.commit_with(|w| w.create_held()).unwrap();
    let role = |db: &osis::Osis| db.grants(g).unwrap().get(&b.into()).map(|x| x.role);
    alice.grant(g, b, Role::Write, Default::default()).unwrap();
    let n = commits(&alice);
    assert!(matches!(alice.grant(g, b, Role::Read, Default::default()), Err(Error::Invalid(_))));
    assert_eq!((role(&alice), commits(&alice)), (Some(Role::Write), n), "nothing written");
    alice.set_role(g, b, Some(Role::Write), SetRoleOpts::default()).unwrap();
    assert_eq!(commits(&alice), n, "the same role writes nothing");
    alice.grant(g, b, Role::Admin, Default::default()).unwrap();
    assert_eq!(role(&alice), Some(Role::Admin));
    alice.set_role(g, b, Some(Role::Read), SetRoleOpts::default()).unwrap();
    assert_eq!(role(&alice), Some(Role::Read));
    assert!(matches!(alice.set_role(g, b, Some(Role::Write), SetRoleOpts { retain_copy: Some(true), ..Default::default() }), Err(Error::Invalid(_))), "retain with a role");
    alice.set_role(g, b, None, SetRoleOpts::default()).unwrap();
    assert_eq!(role(&alice), None);
    assert!(!alice.actors(g).unwrap().iter().any(|h| h.actor == b));
    let n = commits(&alice);
    alice.set_role(g, b, None, SetRoleOpts::default()).unwrap();
    assert_eq!(commits(&alice), n, "no role, nothing to remove");
}

// notes/api.md Sharing and roles, Key actors: one is granted by its text form, known nowhere before; from
// then on it is named by its actor alone, and it is listed, raised, lowered and removed as any.
#[test]
fn a_key_actor_is_granted_by_its_text() {
    let (alice, bob, _) = shared();
    let keys = osis_crypto::KeyActor::from_seed(&osis_crypto::Secret32::from_bytes([9; 32])).keys().clone();
    let text = format!("osis://key-actor/{}", osis::internals::base::base64url::encode(&[&keys.sign, keys.kem()].concat()));
    let key: osis::KeyActor = text.parse().unwrap();
    assert_eq!((key.to_string(), key.actor()), (text.clone(), osis::Actor::Key(keys.id())));
    assert!(text[..text.len() - 1].parse::<osis::KeyActor>().is_err());
    let g = alice.commit_with(|w| w.create_held()).unwrap();
    assert!(alice.grant(g, key.actor(), Role::Read, Default::default()).is_err(), "its keys are known nowhere yet");
    alice.grant(g, &key, Role::Read, Default::default()).unwrap();
    alice.grant(g, key.actor(), Role::Write, Default::default()).unwrap();
    deliver(&alice, &bob);
    for db in [&alice, &bob] {
        let hs = db.actors(g).unwrap();
        let way = hs.iter().find(|h| h.actor == key.actor()).unwrap_or_else(|| panic!("{hs:?}"));
        assert_eq!((way.kind, way.role, &way.through[..]), (osis::ActorKind::Key, Role::Write, &[][..]));
    }
    bob.set_role(g, key.actor(), Some(Role::Read), SetRoleOpts::default()).unwrap();
    assert_eq!(bob.grants(g).unwrap()[&key.actor()].role, Role::Read);
    bob.set_role(g, key.actor(), None, SetRoleOpts::default()).unwrap();
    deliver(&bob, &alice);
    assert!(!alice.grants(g).unwrap().contains_key(&key.actor()));
}

// spec/keys.md §13 Retain: only a grant at read or above retains, so removing a sync
// holder (a relay, `chat relay`) is a plain removal, whatever it or the thing's default says.
#[test]
fn a_sync_holder_is_removed_whatever_retain_says() {
    let (alice, bob) = alice_knows_bob();
    let b = bob.author();
    let g = alice.commit_with(|w| w.create_held()).unwrap();
    alice.set_retain_copies_default(g, true).unwrap();
    for retain_copy in [None, Some(true)] {
        alice.grant(g, b, Role::Sync, Default::default()).unwrap();
        alice.set_role(g, b, None, SetRoleOpts { retain_copy, ..Default::default() }).unwrap();
        assert!(!alice.grants(g).unwrap().contains_key(&b.into()), "removed ({retain_copy:?})");
    }
}

// notes/api.md Sharing and roles (`holders`): a holder through an organization is listed with the organization
// between, at the least role along the way, after the organization itself (nearest first); a holder
// holding by two ways is listed once per way.
#[test]
fn holders_list_every_way_nearest_first() {
    let (alice, bob) = alice_knows_bob();
    let b = bob.author();
    let (g, org) = alice.commit_with(|w| Ok((w.create_held()?, w.create_held()?))).unwrap();
    alice.grant(org, b, Role::Admin, Default::default()).unwrap();
    alice.set_actor(org, true).unwrap();
    alice.grant(g, org, Role::Read, Default::default()).unwrap();
    let hs = alice.actors(g).unwrap();
    let pos = |thing, through: &[osis::Tid]| hs.iter().position(|h| h.actor == thing && h.through == through).unwrap_or_else(|| panic!("{hs:?}"));
    assert!(pos(org, &[]) < pos(b, &[org]), "nearest first: {hs:?}");
    assert_eq!(hs[pos(b, &[org])].role, Role::Read, "the least along the way");
    assert_eq!(hs[pos(org, &[])].kind, osis::ActorKind::Thing);
    alice.grant(g, b, Role::Write, Default::default()).unwrap();
    let hs = alice.actors(g).unwrap();
    let ways: Vec<_> = hs.iter().filter(|h| h.actor == b).map(|h| (h.role, h.through.clone())).collect();
    assert_eq!(ways.len(), 2, "{hs:?}");
    assert!(ways.contains(&(Role::Write, vec![])) && ways.contains(&(Role::Read, vec![org])));
}

// notes/api.md Sharing and roles (`leave`): leaving while holding no role there writes nothing; this node,
// an admin of the target, leaving for another holder is `Invalid` (that is `set_role`'s) and
// writes nothing, a link's join of the same holder included; a holder's own leave ends its role
// at once, and a link it made goes on, no longer listed by it.
#[test]
fn leave_ends_only_own_ways_and_refuses_before_writing() {
    let (alice, bob) = alice_knows_bob();
    let (g, org) = alice.commit_with(|w| Ok((w.create_held()?, w.create_held()?))).unwrap();
    let n = commits(&alice);
    alice.leave(org, g, SetRoleOpts::default()).unwrap();
    assert_eq!(commits(&alice), n, "no role held: nothing written");
    alice.set_actor(org, true).unwrap();
    alice.grant(g, org, Role::Write, Default::default()).unwrap();
    alice.make_link(g, Role::Write, alice.node(), Default::default()).unwrap();
    let k = alice.links_of(g).unwrap()[0].id.thing();
    alice.grant(k, org, Role::Read, Default::default()).unwrap();
    let n = commits(&alice);
    assert!(matches!(alice.leave(org, g, SetRoleOpts::default()), Err(Error::Invalid(_))));
    assert_eq!(commits(&alice), n, "refused before anything is written");
    assert!(alice.grants(k).unwrap().contains_key(&org.into()), "the join of the link stays");
    // bob's own thing, alice a writer of it who makes a link: her leave ends her role only
    deliver(&alice, &bob);
    let t = bob.commit_with(|w| w.create_held()).unwrap();
    bob.grant(t, alice.author(), Role::Admin, Default::default()).unwrap();
    { let mut w = alice.write(); w.hold(alice.node(), t).unwrap(); w.commit().unwrap(); }
    crate::common::told(&bob, &alice, t);
    deliver(&bob, &alice);
    alice.make_link(t, Role::Read, alice.node(), Default::default()).unwrap();
    assert_eq!(alice.role_on(t).unwrap(), Some(Role::Admin));
    // the link's thing has her as its only admin: her leave of it is meant, or refused first
    let k = alice.links_of(t).unwrap()[0].id.thing();
    let n = commits(&alice);
    assert!(matches!(alice.leave(alice.author(), t, SetRoleOpts::default()), Err(Error::LeavesNoAdmin { tid }) if tid == k));
    assert_eq!(commits(&alice), n, "refused before anything is written");
    alice.leave(alice.author(), t, SetRoleOpts { leave_adminless: true, ..Default::default() }).unwrap();
    assert_eq!(alice.role_on(t).unwrap(), None, "no role is left");
    assert!(alice.links_of(t).unwrap().is_empty(), "she left the link's thing too");
    deliver(&alice, &bob);
    let on = bob.grants(t).unwrap();
    assert!(!on.contains_key(&alice.author().into()) && on.contains_key(&k.into()), "a leave ends no link");
}

// spec/history.md §8 (a node does not sign a purge request): a purge request that would drop
// none of the held deltas it names is refused `Permission { needs: Admin }` (admins may always
// purge; a writer it refuses holds write), nothing written; under the default
// (admins only) a writer purges none, not even its own; one written `author_or_admin` it purges.
// A superseded write forgotten is an unknown commit (`Invalid`), as one never received.
#[test]
fn purge_without_the_right_is_refused() {
    let (alice, bob) = alice_knows_bob();
    let g = alice.commit_with(|w| w.create_held()).unwrap();
    alice.grant(g, bob.author(), Role::Write, Default::default()).unwrap();
    { let mut w = bob.write(); w.hold(bob.node(), g).unwrap(); w.commit().unwrap(); }
    crate::common::told(&alice, &bob, g);
    let k = || untyped("t:m.0");
    let hers = commit_with(&alice, |w| w.at(g, k()).set(&s("hers"))).stamp.id;
    deliver(&alice, &bob);
    let refused = |what: osis::Purge| {
        let n = commits(&bob);
        let mut x = bob.write();
        x.at(g, k()).purge(what).unwrap();
        matches!(x.commit(), Err(Error::Permission { tid, needs: Role::Admin }) if tid == g) && commits(&bob) == n
    };
    assert!(refused(osis::Purge::Commit(hers)), "another's write by commit");
    let his = commit_with(&bob, |w| w.at(g, k()).set(&s("his, by default"))).stamp.id;
    assert!(refused(osis::Purge::Commit(his)), "his own, under the default");
    let mine = commit_with(&bob, |w| w.at(g, k()).purge_by(osis::PurgeBy::AuthorOrAdmin).set(&s("his"))).stamp.id;
    commit_with(&bob, |w| w.at(g, k()).purge(osis::Purge::Commit(mine)));
    // an admin purges another's write still held
    let again = commit_with(&bob, |w| w.at(g, k()).set(&s("again"))).stamp.id;
    deliver(&bob, &alice);
    commit_with(&alice, |w| w.at(g, k()).purge(osis::Purge::Commit(again)));
    // a write superseded with no history kept is forgotten: its commit is unknown, as one never
    // received (no roles judged)
    let mut x = alice.write();
    x.at(g, k()).purge(osis::Purge::Commit(his)).unwrap();
    let r = x.commit();
    assert!(matches!(&r, Err(Error::Invalid(m)) if m.starts_with("unknown commit")), "{r:?}");
}

// promise: fork-switchable
// spec/validity.md §5.1 (Trust set: a node's side is its own), notes/api.md Forks: two admins
// remove each other, neither having seen the other's removal; a third node takes the side of the
// removal it held first, is told, lists the fork and can switch; each party stands with
// itself. A fork's id reads back from its text; a side of
// another kind is `Invalid`.
#[test]
fn forks_listed_told_and_chosen() {
    let ahead = crate::common::clock();
    let (a, c) = (db(1), db(3));
    let b = osis::internals::create(crate::common::cfg(2, osis::MemStore::new(), &ahead)).unwrap();
    deliver(&b, &a);
    deliver(&c, &a);
    let g = a.commit_with(|w| w.create_held()).unwrap();
    a.grant(g, b.author(), Role::Admin, Default::default()).unwrap();
    a.grant(g, c.author(), Role::Read, Default::default()).unwrap();
    // each writes only what it holds
    { let mut w = b.write(); w.hold(b.node(), g).unwrap(); w.commit().unwrap(); }
    { let mut w = c.write(); w.hold(c.node(), g).unwrap(); w.commit().unwrap(); }
    deliver(&a, &b);
    deliver(&a, &c);
    crate::common::told(&a, &b, g);
    crate::common::told(&a, &c, g);
    // the later of the two, held first (spec/validity.md §5.1)
    ahead.advance(1_000);
    b.set_role(g, a.author(), None, SetRoleOpts::default()).unwrap();
    a.set_role(g, b.author(), None, SetRoleOpts::default()).unwrap();
    deliver(&b, &c);
    deliver(&a, &c);
    deliver(&a, &b);
    deliver(&b, &a);
    c.settle();
    let holds = |db: &osis::Osis, x: osis::Tid| db.grants(g).unwrap().contains_key(&x.into());
    assert!(!holds(&c, a.author()) && holds(&c, b.author()), "b's removal was here first");
    // what makes it, and who would hold a role by each
    let of = |listed: &[Vec<osis::Taking>], x: &osis::Osis| listed[0].iter().find(|f| f.author == x.author()).cloned().unwrap();
    let (listed, left) = c.forks().unwrap();
    assert_eq!((listed.len(), listed[0].len(), left), (1, 2, 0), "{listed:?}");
    let (by_a, by_b) = (of(&listed, &a), of(&listed, &b));
    assert_eq!((by_a.thing, by_a.actor, by_a.stands), (g, Some(b.author().into()), false));
    assert_eq!((by_b.thing, by_b.actor, by_b.stands), (g, Some(a.author().into()), true));
    let would = |f: &osis::Taking, x: &osis::Osis| f.roles.contains(&(x.author().into(), Role::Admin));
    assert!(would(&by_a, &a) && !would(&by_a, &b) && would(&by_b, &b) && !would(&by_b, &a));
    // it asks nothing, so it tells nothing
    assert!(!crate::common::notified(&c).iter().any(|(k, _)| matches!(k, osis::core::NotificationKind::Fork(_))));
    assert!(matches!(c.choose_side(by_a.commit, Some(c.author().into())), Err(osis::Error::Invalid(_))), "no removal of c");
    for (take, x, y) in [(&by_a, &a, &b), (&by_b, &b, &a)] {
        c.choose_side(take.commit, take.actor).unwrap();
        assert!(holds(&c, x.author()) && !holds(&c, y.author()));
        let (now, _) = c.forks().unwrap();
        assert!(of(&now, x).stands && !of(&now, y).stands);
    }
    assert!(holds(&a, a.author()) && !holds(&a, b.author()), "each party stands with itself");
    assert!(holds(&b, b.author()) && !holds(&b, a.author()));
}

// spec/validity.md §5.4: three admins remove each other in a ring, so whoever hears it has no side. Until it takes one, all
// it asks of the thing fails as pending, and nothing the thing refers to is told.
#[test]
fn a_thing_pending_on_a_fork_is_not_read() {
    let all = [db(1), db(2), db(3), db(4)];
    let [a, b, d, c] = &all;
    mesh(&all.iter().collect::<Vec<_>>());
    let (g, to) = a.commit_with(|w| Ok((w.create_held()?, w.create_held()?))).unwrap();
    { let mut w = a.write(); w.hold(g, to).unwrap(); w.at(g, untyped("t:x.0")).set(&s("on g")).unwrap(); w.commit().unwrap(); }
    for (x, role) in [(b, Role::Admin), (d, Role::Admin), (c, Role::Read)] {
        a.grant(g, x.author(), role, Default::default()).unwrap();
        let mut w = x.write();
        w.hold(x.node(), g).unwrap();
        w.commit().unwrap();
        deliver(a, x);
        crate::common::told(a, x, g);
    }
    mesh(&all.iter().collect::<Vec<_>>());
    let scope = osis::Scope::Thing(g);
    let asks: [(&str, &dyn Fn() -> osis::Result<bool>); 10] = [
        ("get", &|| Ok(c.at(g, untyped("t:x.0")).get()?.is_some())),
        ("aspects", &|| Ok(!c.aspects(g)?.is_empty())),
        ("has_content", &|| c.has_content(g)),
        ("role_on", &|| Ok(c.role_on(g)?.is_some())),
        ("grants", &|| Ok(!c.grants(g)?.is_empty())),
        ("actors", &|| Ok(!c.actors(g)?.is_empty())),
        ("created", &|| Ok(c.created(g)?.is_some())),
        ("changed", &|| Ok(c.changed(g)?.is_some())),
        ("writes", &|| c.writes(&scope, &Default::default()).map(|_| true)),
        ("holds", &|| c.holds(g, to)),
    ];
    let links = || c.backlinks(to, &Default::default()).unwrap().backlinks.iter().any(|l| l.tid == g);
    asks.iter().for_each(|(name, ask)| assert!(ask().unwrap(), "{name}"));
    assert!(links());
    for (x, y) in [(a, b), (b, d), (d, a)] {
        x.set_role(g, y.author(), None, SetRoleOpts::default()).unwrap();
    }
    [a, b, d].iter().for_each(|x| deliver(x, c));
    c.settle();
    for (name, ask) in &asks {
        assert!(matches!(ask(), Err(osis::Error::Pending { tid }) if tid == g), "{name}: {:?}", ask());
    }
    assert!(!links());
    let (forks, _) = c.forks().unwrap();
    c.choose_side(forks[0][0].commit, forks[0][0].actor).unwrap();
    asks.iter().for_each(|(name, ask)| assert!(ask().unwrap(), "{name}"));
    assert!(links());
}

// A write is never refused or split for its paths (notes/path-form.md; spec/wire.md §4 `Split`): one `Write` changing things its
// author reaches through different things is one commit, never refused or split: Bob writes G,
// which he reaches through organization H, and his own thing O, and mints a thing with admin G. Carol, who reads
// both G and O, and Alice, who reads G alone, each read what that commit wrote on what they read.
#[test]
fn the_owners_rule_one_write_through_different_holders_is_one_commit() {
    let (alice, bob, carol) = (db(1), db(2), db(3));
    let all = [&alice, &bob, &carol];
    mesh(&all);
    let (g, h) = alice.commit_with(|w| Ok((w.create_held_actor()?, w.create_held()?))).unwrap();
    alice.grant(h, bob.author(), Role::Write, Default::default()).unwrap();
    alice.set_actor(h, true).unwrap();
    alice.grant(g, h, Role::Write, Default::default()).unwrap();
    alice.grant(g, carol.author(), Role::Read, Default::default()).unwrap();
    let o = bob.commit_with(|w| w.create_held()).unwrap();
    bob.grant(o, carol.author(), Role::Read, Default::default()).unwrap();
    mesh(&all);
    // Bob holds what he writes (spec/sync-set.md §2 Writing): H, which he acts through, and G
    { let mut w = bob.write(); w.hold(bob.node(), h).unwrap(); w.commit().unwrap(); }
    crate::common::told(&alice, &bob, h);
    { let mut w = bob.write(); w.hold(bob.node(), g).unwrap(); w.commit().unwrap(); }
    crate::common::told(&alice, &bob, g);
    { let mut w = carol.write(); w.hold(carol.node(), g).unwrap(); w.commit().unwrap(); }
    crate::common::told(&alice, &carol, g);
    { let mut w = carol.write(); w.hold(carol.node(), o).unwrap(); w.commit().unwrap(); }
    crate::common::told(&bob, &carol, o);
    mesh(&all);
    let k = || untyped("t:x.0");
    let before: std::collections::BTreeSet<_> = bob.engine(|e| e.commit_ids()).into_iter().collect();
    let mut w = bob.write();
    w.at(g, k()).set(&s("on g")).unwrap();
    w.at(o, k()).set(&s("on o")).unwrap();
    let x = w.create_held_with_admin(g).unwrap();
    w.at(x, k()).set(&s("of g")).unwrap();
    w.commit().unwrap().unwrap();
    // the write's commits: a role commit after it is a duty it made due (G, minting X, now holds
    // admin for keys, so a KEM key is due on G: spec/crypto.md §3), no part of the write
    let new: Vec<_> = bob.engine(|e| e.commit_ids()).into_iter().filter(|id| !before.contains(id) && !bob.engine(|e| e.header(id)).is_some_and(|h| h.kind.is_role())).collect();
    assert_eq!(new.len(), 1, "one commit");
    assert!(bob.engine(|e| e.header(&new[0]).unwrap().is_split()), "each thing its own path");
    mesh(&all);
    for (who, db) in [("carol", &carol), ("alice", &alice)] {
        assert_eq!(db.at(g, k()).get().unwrap(), Some(s("on g")), "{who} reads G");
        assert_eq!(db.at(x, k()).get().unwrap(), Some(s("of g")), "{who} reads the thing minted with admin G");
    }
    assert_eq!(carol.at(o, k()).get().unwrap(), Some(s("on o")), "carol reads O");
    assert_eq!(alice.at(o, k()).get().unwrap(), None, "alice reads no O");
}

// spec/keys.md §2 Derived keys: things minted with admin G derive their keys from G's, so
// minting rotates nothing of G, and a thing nobody shared stores nothing for keys: no role commit
// and no `keys.0` or `secrets.0` from n mints to 10n.
#[test]
fn minting_under_a_thing_rotates_it_not() {
    use osis::internals::schema::core_types as ct;
    let (alice, bob) = (db(1), db(2));
    mesh(&[&alice, &bob]);
    let g = alice.commit_with(|w| w.create_held_actor()).unwrap();
    // G shared: a key of its own
    alice.grant(g, bob.author(), Role::Read, Default::default()).unwrap();
    let roles = |db: &osis::Osis| db.engine(|e| e.commit_ids()).into_iter().filter(|id| db.engine(|e| e.header(id)).is_some_and(|h| h.kind.is_role())).count();
    let before = roles(&alice);
    let mint = |n: usize| (0..n).map(|_| alice.commit_with(|w| w.create_held_with_admin(g)).unwrap()).collect::<Vec<_>>();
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
        d.settle();
    }
}

// spec/permissions.md, Who holds roles (a role M holds on G never depends on who is in M),
// spec/sync-judgement.md §2 (Permissions units): Carol reads G, which organization M (Bob's, Alice a reader of it
// too) writes; Bob removes Erin, a writer of M. Carol's node holds the removal with M's new key
// by M's permissions unit (it is how G's writers count Erin out), but it shows her no roster of M, before or after: only
// G's, and M's to Bob, nor M's `roles.0` (read as the roster). Once Carol reads M her watch on M's grants hears its roster, and hears it
// hidden once she reads it no more.
#[test]
fn a_parents_reader_sees_no_roster_of_its_member_org() {
    let (alice, bob, carol, erin) = (db(1), db(2), db(3), db(4));
    let all = [&alice, &bob, &carol, &erin];
    mesh(&all);
    let m = bob.commit_with(|w| w.create_held()).unwrap();
    bob.set_actor(m, true).unwrap();
    bob.grant(m, erin.author(), Role::Write, Default::default()).unwrap();
    bob.grant(m, alice.author(), Role::Read, Default::default()).unwrap();
    mesh(&all);
    // alice holds the organization she reads
    { let mut w = alice.write(); w.hold(alice.node(), m).unwrap(); w.commit().unwrap(); }
    crate::common::told(&bob, &alice, m);
    mesh(&all);
    let g = alice.commit_with(|w| w.create_held()).unwrap();
    alice.grant(g, m, Role::Write, Default::default()).unwrap();
    alice.grant(g, carol.author(), Role::Read, Default::default()).unwrap();
    mesh(&all);
    { let mut w = carol.write(); w.hold(carol.node(), g).unwrap(); w.commit().unwrap(); }
    crate::common::told(&alice, &carol, g);
    mesh(&all);
    assert!(carol.grants(g).unwrap().contains_key(&m.into()), "G's roster shows to its reader");
    assert!(carol.grants(m).unwrap().is_empty(), "no roster of M");
    let roles = || carol.at(m, osis::DynamicAspectKey::untyped(osis::Ak::new("roles.0").unwrap())).get().unwrap();
    assert_eq!(roles(), None, "nor M's `roles.0`");
    bob.set_role(m, erin.author(), None, SetRoleOpts::default()).unwrap();
    mesh(&all);
    assert!(!bob.grants(m).unwrap().contains_key(&erin.author().into()), "Erin left M");
    assert!(carol.grants(m).unwrap().is_empty(), "no roster of M once Erin left");
    assert!(carol.actors(g).unwrap().iter().all(|h| h.actor != erin.author()), "nor through G's holders");
    // once Carol reads M (a roster change on a thing M holds through, not on M's), her watch on M's grants
    // hears its roster
    let t = bob.commit_with(|w| w.create_held()).unwrap();
    bob.set_actor(t, true).unwrap();
    bob.grant(m, t, Role::Read, Default::default()).unwrap();
    mesh(&all);
    let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let h = heard.clone();
    let _sub = carol.on_grants_change(m, move |_, r| h.lock().unwrap().push(r.unwrap())).unwrap();
    bob.grant(t, carol.author(), Role::Read, Default::default()).unwrap();
    // a role counts on what she holds (spec/sync-set.md §2)
    for x in [t, m] {
        { let mut w = carol.write(); w.hold(carol.node(), x).unwrap(); w.commit().unwrap(); }
        crate::common::told(&bob, &carol, x);
    }
    mesh(&all);
    assert_eq!(carol.role_on(m).unwrap(), Some(Role::Read), "Carol reads M through T");
    assert!(carol.grants(m).unwrap().contains_key(&t.into()), "M's roster shows to its reader");
    assert!(roles().is_some(), "M's `roles.0` too");
    assert!(heard.lock().unwrap().last().is_some_and(|g| g.contains_key(&t.into())), "her watch heard it: {:?}", heard.lock().unwrap());
    // and once she no longer reads M (T's roster changed, M's not), it hears the roster hidden
    bob.set_role(t, carol.author(), None, SetRoleOpts::default()).unwrap();
    mesh(&all);
    assert_eq!(carol.role_on(m).unwrap(), None, "Carol left T");
    assert!(carol.grants(m).unwrap().is_empty(), "no roster of M");
    assert_eq!(roles(), None, "nor its `roles.0`");
    assert!(heard.lock().unwrap().last().is_some_and(|g| g.is_empty()), "her watch heard it hidden: {:?}", heard.lock().unwrap());
}

// notes/api.md (Sharing and roles, The last admin): the last admin's
// removal, lowering or leave is `LeavesNoAdmin`, naming the thing, and changes nothing;
// the same call with `leave_adminless` goes through, and the thing then has no admin.
#[test]
fn the_last_admin_is_refused_unless_meant() {
    let alice = db(1);
    let mut w = alice.write();
    let t = w.create_held().unwrap();
    w.commit().unwrap();
    // the thing's one admin: the account it was minted with
    let me = crate::common::home(&alice);
    let no_admin = |r: osis::Result<()>| matches!(r, Err(Error::LeavesNoAdmin { tid }) if tid == t);
    assert!(no_admin(alice.set_role(t, me, None, SetRoleOpts::default())), "a removal");
    assert!(no_admin(alice.set_role(t, me, Some(Role::Write), SetRoleOpts::default())), "a lowering");
    assert!(no_admin(alice.leave(me, t, SetRoleOpts::default())), "a leave");
    assert_eq!(alice.role_on(t).unwrap(), Some(Role::Admin), "nothing changed");
    alice.leave(me, t, SetRoleOpts { leave_adminless: true, ..Default::default() }).unwrap();
    assert_eq!(alice.role_on(t).unwrap(), None);
    assert!(alice.grants(t).unwrap().values().all(|g| g.role != Role::Admin), "no admin");
}

/// `from` grants `to` `role` on `t`, and `to` holds `t`.
fn given(from: &osis::Osis, to: &osis::Osis, t: osis::Tid, role: Role) {
    from.grant(t, to.author(), role, Default::default()).unwrap();
    { let mut w = to.write(); w.hold(to.node(), t).unwrap(); w.commit().unwrap(); }
    crate::common::told(from, to, t);
    deliver(from, to);
}

// notes/api-design.md: what a node is not shown is no "nothing to do". A node keeping a thing in a blind store
// is shown no roster, yet its leave ends its role; taking a role away on a thing it does not know or
// may not change is refused.
#[test]
fn a_role_change_where_no_roster_is_shown_does_not_pass_as_done() {
    let (alice, bob) = alice_knows_bob();
    let (g, x) = alice.commit_with(|w| Ok((w.create_held()?, w.create_held()?))).unwrap();
    assert!(matches!(bob.set_role(x, alice.author(), None, SetRoleOpts::default()), Err(Error::UnknownThing { tid }) if tid == x));
    assert!(matches!(bob.leave(bob.author(), x, SetRoleOpts::default()), Err(Error::UnknownThing { tid }) if tid == x));
    given(&alice, &bob, g, Role::Sync);
    assert_eq!(bob.role_on(g).unwrap(), Some(Role::Sync));
    assert!(bob.grants(g).unwrap().is_empty(), "shown no roster");
    assert!(matches!(bob.set_role(g, alice.author(), None, SetRoleOpts::default()), Err(Error::Permission { tid, needs: Role::Admin }) if tid == g));
    bob.leave(bob.author(), g, SetRoleOpts::default()).unwrap();
    assert_eq!(bob.role_on(g).unwrap(), None);
    deliver(&bob, &alice);
    assert!(!alice.grants(g).unwrap().contains_key(&bob.author().into()), "left");
}

// A link's thing is a link where it shares its target, and any actor elsewhere: granted a role on another
// thing, a joiner's leave of that one keeps it on the link's target.
#[test]
fn a_links_thing_is_a_link_on_its_target_alone() {
    let (alice, bob) = alice_knows_bob();
    let (g, h) = alice.commit_with(|w| Ok((w.create_held()?, w.create_held()?))).unwrap();
    alice.make_link(g, Role::Read, alice.node(), Default::default()).unwrap();
    let k = alice.links_of(g).unwrap()[0].id.thing();
    alice.grant(h, k, Role::Read, Default::default()).unwrap();
    let kind = |t| alice.actors(t).unwrap().into_iter().find(|a| a.actor == k && a.through.is_empty()).unwrap().kind;
    assert_eq!((kind(g), kind(h)), (osis::ActorKind::Link, osis::ActorKind::Thing));
    given(&alice, &bob, k, Role::Read);
    for t in [g, h] {
        { let mut w = bob.write(); w.hold(bob.node(), t).unwrap(); w.commit().unwrap(); }
        crate::common::told(&alice, &bob, t);
    }
    deliver(&alice, &bob);
    assert_eq!((bob.role_on(g).unwrap(), bob.role_on(h).unwrap()), (Some(Role::Read), Some(Role::Read)));
    assert!(matches!(bob.leave(bob.author(), h, SetRoleOpts::default()), Err(Error::Invalid(_))), "its role is K's");
    assert_eq!(bob.role_on(g).unwrap(), Some(Role::Read), "still on the link's target");
    bob.leave(bob.author(), g, SetRoleOpts::default()).unwrap();
    assert_eq!(bob.role_on(g).unwrap(), None);
}

// `links` lists what works at the role it gives now: an admin of the target lowers or removes the link's thing
// there like any actor.
#[test]
fn links_say_the_role_they_give_now() {
    let (alice, _, _) = shared();
    let g = alice.commit_with(|w| w.create_held()).unwrap();
    alice.make_link(g, Role::Write, alice.node(), Default::default()).unwrap();
    let k = alice.links().unwrap()[0].id.thing();
    assert_eq!(alice.links().unwrap()[0].role, Role::Write);
    alice.set_role(g, k, Some(Role::Read), SetRoleOpts::default()).unwrap();
    assert_eq!(alice.links().unwrap()[0].role, Role::Read);
    alice.set_role(g, k, None, SetRoleOpts::default()).unwrap();
    assert!(alice.links().unwrap().is_empty(), "it gives nothing");
}

// A client reading a thing is shown who joined it by a link, as the node itself is.
#[test]
fn a_client_sees_a_links_joiners() {
    use osis::internals::Internals as _;
    let (alice, _, _) = shared();
    let (g, org) = alice.commit_with(|w| Ok((w.create_held()?, w.create_held_actor()?))).unwrap();
    let (client, _) = alice.add_client(alice.node(), None).unwrap();
    alice.grant(g, client, Role::Read, Default::default()).unwrap();
    alice.make_link(g, Role::Read, alice.node(), Default::default()).unwrap();
    let k = alice.links_of(g).unwrap()[0].id.thing();
    alice.grant(k, org, Role::Read, Default::default()).unwrap();
    let joined = |db: &osis::Osis| db.actors(g).unwrap().into_iter().filter(|a| a.through == [k]).collect::<Vec<_>>();
    assert!(joined(&alice).iter().any(|a| a.actor == org));
    assert_eq!(joined(&alice.acting_as(client)), joined(&alice));
}

/// Alice's Org with Bob and Carol its admins, and Doc, which Org administers and Alice does not hold: Bob let Dave write it.
struct Office {
    alice: osis::Osis,
    bob: osis::Osis,
    carol: osis::Osis,
    dave: osis::Osis,
    org: osis::Tid,
    doc: osis::Tid,
    clock: std::sync::Arc<osis::internals::ManualClock>,
}

fn takes_up(from: &osis::Osis, to: &osis::Osis, t: osis::Tid) {
    let mut w = to.write();
    w.hold(to.node(), t).unwrap();
    w.commit().unwrap();
    crate::common::told(from, to, t);
}

fn office() -> Office {
    let clock = crate::common::clock();
    let [alice, bob, carol, dave] = [1, 2, 3, 4].map(|i| osis::internals::create(crate::common::cfg(i, osis::MemStore::new(), &clock)).unwrap());
    mesh(&[&alice, &bob, &carol, &dave]);
    let org = alice.commit_with(|w| w.create_held()).unwrap();
    alice.set_actor(org, true).unwrap();
    for x in [&bob, &carol] {
        alice.grant(org, x.author(), Role::Admin, Default::default()).unwrap();
        takes_up(&alice, x, org);
        deliver(&alice, x);
    }
    let doc = bob.commit_with(|w| { let d = w.create(org, None)?; w.hold(bob.node(), d)?; Ok(d) }).unwrap();
    bob.grant(doc, dave.author(), Role::Write, Default::default()).unwrap();
    takes_up(&bob, &carol, doc);
    takes_up(&bob, &dave, doc);
    deliver(&bob, &carol);
    deliver(&bob, &dave);
    Office { alice, bob, carol, dave, org, doc, clock }
}

fn note(db: &osis::Osis, t: osis::Tid) -> Option<osis::Value> {
    db.at(t, untyped("t:x.0")).get().unwrap()
}

// spec/validity.md §1.7, §1.8, through sync: Alice revokes Bob from Org and does not hold Doc, so her list says nothing of what
// he did there. Dave is out as his node hears of it, and in again by Carol's, which had Bob's grant in time and says so unasked.
// Erin, whom Bob let in unseen by Carol, stays out.
#[test]
fn whom_a_revoked_admin_let_in_stays_on_anothers_word() {
    let Office { alice, bob, carol, dave, org, doc, clock } = office();
    { let mut w = dave.write(); w.at(doc, untyped("t:x.0")).set(&s("dave's")).unwrap(); w.commit().unwrap(); }
    deliver(&dave, &carol);
    let erin = db(5);
    mesh(&[&bob, &erin]);
    bob.grant(doc, erin.author(), Role::Read, Default::default()).unwrap();
    clock.advance(1_000);
    alice.set_role(org, bob.author(), None, SetRoleOpts::default()).unwrap();
    assert!(alice.grants(doc).unwrap().is_empty(), "alice does not hold it");
    deliver(&alice, &dave);
    assert_eq!(dave.role_on(doc).unwrap(), None, "nobody else has spoken");
    deliver(&alice, &carol);
    deliver(&bob, &carol);
    let role = |x: &osis::Osis| carol.grants(doc).unwrap().get(&x.author().into()).map(|g| g.role);
    assert_eq!((role(&dave), role(&erin)), (Some(Role::Write), None));
    // (what he dropped as he was out is asked for once he is in)
    deliver(&carol, &dave);
    deliver(&carol, &dave);
    assert_eq!(dave.role_on(doc).unwrap(), Some(Role::Write));
    assert_eq!((note(&carol, doc), note(&dave, doc)), (Some(s("dave's")), Some(s("dave's"))));
    assert!(!carol.grants(org).unwrap().contains_key(&bob.author().into()));
}

// spec/validity.md §1.7: Carol revoked Bob, naming whom he had let in, and Alice revokes Carol. Alice's list names that grant too,
// as Carol's word for it falls with her, so nobody needs to vouch.
#[test]
fn a_revokes_list_names_what_the_lists_it_names_keep() {
    let clock = crate::common::clock();
    let [alice, bob, carol, dave] = [1, 2, 3, 4].map(|i| osis::internals::create(crate::common::cfg(i, osis::MemStore::new(), &clock)).unwrap());
    mesh(&[&alice, &bob, &carol, &dave]);
    let t = alice.commit_with(|w| w.create_held()).unwrap();
    for x in [&bob, &carol] {
        alice.grant(t, x.author(), Role::Admin, Default::default()).unwrap();
        takes_up(&alice, x, t);
        deliver(&alice, x);
    }
    bob.grant(t, dave.author(), Role::Write, Default::default()).unwrap();
    for (from, to, out) in [(&bob, &carol, &bob), (&carol, &alice, &carol)] {
        deliver(from, to);
        clock.advance(1_000);
        to.set_role(t, out.author(), None, SetRoleOpts::default()).unwrap();
    }
    assert!(alice.grants(t).unwrap().contains_key(&dave.author().into()));
    let vouched = alice.engine(|e| e.commit_ids().iter().any(|c| e.header(c).unwrap().aspects.iter().any(|a| a.ak.as_str() == "vouches.0")));
    assert!(!vouched);
}

// spec/validity.md §1.5, 3, §1.8 Giving way: A removed B, B removed D and D removed A, and C, who hears them all, has no side: the
// thing is pending there. B gives way: B is out at every node, B's removal of D falls and D's of A stands, and nobody is asked.
#[test]
fn one_who_gives_way_ends_the_fork_for_everybody() {
    let clock = crate::common::clock();
    let [a, b, c, d] = [1, 2, 3, 4].map(|i| osis::internals::create(crate::common::cfg(i, osis::MemStore::new(), &clock)).unwrap());
    mesh(&[&a, &b, &c, &d]);
    let g = a.commit_with(|w| w.create_held()).unwrap();
    for (x, role) in [(&b, Role::Admin), (&c, Role::Read)] {
        a.grant(g, x.author(), role, Default::default()).unwrap();
        takes_up(&a, x, g);
        deliver(&a, x);
    }
    // a ring of three leaves whoever hears it with no side
    a.grant(g, d.author(), Role::Admin, Default::default()).unwrap();
    takes_up(&a, &d, g);
    [&b, &c, &d].iter().for_each(|x| deliver(&a, x));
    clock.advance(1_000);
    for (x, y) in [(&a, &b), (&b, &d), (&d, &a)] {
        x.set_role(g, y.author(), None, SetRoleOpts::default()).unwrap();
    }
    [&a, &b, &d].iter().for_each(|x| deliver(x, &c));
    c.settle();
    assert!(matches!(c.grants(g), Err(Error::Pending { .. })));
    deliver(&d, &b);
    deliver(&a, &b);
    let (forks, _) = b.forks().unwrap();
    let of_b = forks.iter().flatten().find(|t| t.actor == Some(b.author().into())).unwrap().clone();
    b.choose_side(of_b.commit, of_b.actor).unwrap();
    deliver(&b, &c);
    c.settle();
    let who = |db: &osis::Osis| [&a, &b, &d].map(|x| db.grants(g).unwrap().contains_key(&x.author().into()));
    assert_eq!(c.forks().unwrap().0.len(), 0);
    assert_eq!(who(&c), [false, false, true], "b's removal of d fell, so d's of a stands");
    { let mut w = d.write(); w.at(g, untyped("t:x.0")).set(&s("d's")).unwrap(); w.commit().unwrap(); }
    deliver(&d, &c);
    assert_eq!(note(&c, g), Some(s("d's")));
}

/// `office`, where Bob has made Frank an admin of Doc, all hearing it, and then removes him `after` ms.
fn office_with_frank(after: u64) -> (Office, osis::Osis) {
    let o = office();
    let frank = osis::internals::create(crate::common::cfg(5, osis::MemStore::new(), &o.clock)).unwrap();
    mesh(&[&o.bob, &frank]);
    o.clock.advance(1_000);
    o.bob.grant(o.doc, frank.author(), Role::Admin, Default::default()).unwrap();
    takes_up(&o.bob, &frank, o.doc);
    [&frank, &o.carol, &o.dave].iter().for_each(|x| deliver(&o.bob, x));
    o.clock.advance(after);
    o.bob.set_role(o.doc, frank.author(), None, SetRoleOpts::default()).unwrap();
    (o, frank)
}

/// The removal of `actor` in a fork `db` lists.
fn removal_of(db: &osis::Osis, actor: osis::Tid) -> osis::Taking {
    db.forks().unwrap().0.into_iter().flatten().find(|t| t.actor == Some(actor.into())).unwrap()
}

// spec/validity.md §1.8 Giving way, by a role through Org: Bob removes Frank by it, and Frank Org. Bob gives way, and Org is out for
// all. Where he removed Frank in the instant he had let him in, no leave fits between: his choice is his node's alone, and
// Dave's node, on his side, is not asked.
#[test]
fn one_gives_way_for_the_organization_they_act_by() {
    for (after, over) in [(1_000, true), (0, false)] {
        let (Office { bob, carol, dave, org, doc, .. }, frank) = office_with_frank(after);
        frank.set_role(doc, org, None, SetRoleOpts::default()).unwrap();
        for (from, to) in [(&bob, &carol), (&bob, &dave), (&frank, &carol), (&frank, &dave), (&frank, &bob)] {
            deliver(from, to);
        }
        let t = removal_of(&bob, org);
        bob.choose_side(t.commit, t.actor).unwrap();
        assert!(!bob.grants(doc).unwrap().contains_key(&org.into()));
        [&carol, &dave].iter().for_each(|x| deliver(&bob, x));
        assert_eq!(carol.role_on(doc).unwrap(), (!over).then_some(Role::Admin));
        let on = dave.grants(doc).unwrap();
        assert_eq!([org, frank.author()].map(|a| on.contains_key(&a.into())), [!over, over], "{after}");
        assert_eq!(dave.forks().unwrap().0.is_empty(), over);
    }
}

// spec/validity.md §1.8 Giving way: Bob removes Frank by a role of his own, Carol by Org's, and Frank both Bob and Org. Bob takes
// the removal of Org, which he administers and did not act by: that is his node's choice alone, and Org keeps its role.
#[test]
fn a_choice_against_ones_organization_takes_it_out_for_nobody_else() {
    let Office { bob, carol, dave, org, clock, .. } = office();
    let frank = osis::internals::create(crate::common::cfg(5, osis::MemStore::new(), &clock)).unwrap();
    mesh(&[&bob, &frank]);
    let page = bob.commit_with(|w| w.create_held()).unwrap();
    for (a, role) in [(org, Role::Admin), (frank.author(), Role::Admin), (dave.author(), Role::Read)] {
        bob.grant(page, a, role, Default::default()).unwrap();
    }
    for x in [&frank, &carol, &dave] {
        takes_up(&bob, x, page);
        deliver(&bob, x);
    }
    clock.advance(1_000);
    for x in [&bob, &carol] {
        x.set_role(page, frank.author(), None, SetRoleOpts::default()).unwrap();
    }
    for a in [org, bob.author()] {
        frank.set_role(page, a, None, SetRoleOpts::default()).unwrap();
    }
    for (from, to) in [(&bob, &dave), (&carol, &dave), (&frank, &dave), (&carol, &bob), (&frank, &bob)] {
        deliver(from, to);
    }
    let t = removal_of(&bob, org);
    bob.choose_side(t.commit, t.actor).unwrap();
    deliver(&bob, &dave);
    assert!(dave.grants(page).unwrap().contains_key(&org.into()));
}
