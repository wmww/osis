use osis::internals::Internals as _;
use crate::{clock, drive, opening, paired, person, synced};
use osis::internals::ManualNet;
use osis::internals::core_types::NotificationKind as N;
use osis::{Error, Osis, Role, RoleOpts, Tid};
use osis_account::schema::REALM;
use osis_account::{Account, AccountNode, Realm};

/// The keys of the nodes with a dial entry on `t` at `db` (spec/sync-set.md §1).
fn dials(db: &Osis, t: Tid) -> Vec<Vec<u8>> {
    db.at(t, osis::internals::core_types::DIAL).get().unwrap().unwrap_or_default().into_values().map(|d| d.key).collect()
}

/// A thing the person makes, named `name`: minted with the account's actor, held from its home.
pub fn make(db: &Osis, a: &Account, name: &str) -> Tid {
    let mut w = db.write();
    let t = w.create(a.actor(), None).unwrap();
    w.at(a.home(), osis::core::HOLDS).add(&osis::Strong(t)).unwrap();
    w.at(t, osis::core::NAME).set(&name.to_string()).unwrap();
    w.commit().unwrap();
    t
}

// notes/accounts.md Minting: the account is a thing of its own, the node its admin, keeping
// its settings and dial entry on it; its profile names it and carries the entry too, not public; a
// node makes one account at most, and a node that made none acts for none.
#[test]
fn minting_an_account() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let (db, a, _) = person(&net, 1, &c);
    assert_eq!(Account::of(&db).unwrap(), Some(a));
    assert_ne!(a.thing(), db.node_root(), "the account is not the node");
    assert_eq!(db.at(db.node_root(), osis::core::SETTINGS).get().unwrap(), Some(osis::Weak(a.thing())));
    assert_eq!(a.nodes(&db).unwrap(), [AccountNode { node: db.actor(), role: Role::Admin }]);
    let p = a.realm().profile(&db).unwrap().expect("a profile");
    let of = osis::internals::untyped("realm:of.0");
    assert_eq!(db.at(p, of).get().unwrap(), Some(osis::Value::bytes(a.actor().as_bytes())));
    assert_eq!(db.at(p, osis::core::GRANTS).get().unwrap().unwrap_or_default().into_keys().collect::<Vec<_>>(), [a.actor()], "the account's alone");
    let key = dials(&db, a.thing());
    assert_eq!(key.len(), 1, "its entry on the account");
    assert_eq!(dials(&db, p), key, "and on the profile");
    assert!(matches!(Account::make(&db), Err(Error::Invalid(_))), "one account per node");
    let bare = osis::internals::create(opening(&net, 2, &c, Vec::new())).unwrap();
    assert_eq!(Account::of(&bare).unwrap(), None);
}

// notes/accounts.md Pairing and Revoking: a paired node, configured to dial nothing, reaches
// the pairer by the offer's dial hints; it acts for the account, both are its admin nodes, what one
// makes for the account reaches the other both ways; a revoked node is its node no more, its dial
// entries gone. A request to another offer pairs nothing.
#[test]
fn pairing_and_revoking_a_node() {
    let (net, c, first, b) = paired();
    let (db, a, _) = &first;
    assert_eq!(Account::of(&b).unwrap(), Some(*a));
    // the offer's link ended
    assert_eq!(db.links().unwrap(), []);
    let mut nodes = a.nodes(db).unwrap();
    nodes.sort_by_key(|n| n.node);
    let mut want = vec![AccountNode { node: db.actor(), role: Role::Admin }, AccountNode { node: b.actor(), role: Role::Admin }];
    want.sort_by_key(|n| n.node);
    assert_eq!(nodes, want);
    let mut there = a.nodes(&b).unwrap();
    there.sort_by_key(|n| n.node);
    assert_eq!(there, want, "alike at the paired node");
    let t = make(db, a, "from the first");
    drive(&net, synced(db, db.node_root()));
    drive(&net, synced(&b, b.node_root()));
    assert_eq!(b.at(t, osis::core::NAME).get().unwrap().as_deref(), Some("from the first"));
    let u = make(&b, a, "from the second");
    drive(&net, synced(&b, b.node_root()));
    drive(&net, synced(db, db.node_root()));
    assert_eq!(db.at(u, osis::core::NAME).get().unwrap().as_deref(), Some("from the second"));
    assert_eq!(dials(db, a.thing()).len(), 2, "each node's entry");
    // an offer pairs only the node that took it
    let o = opening(&net, 3, &c, Vec::new());
    let first = a.offer_pairing(db).unwrap();
    let join = osis_account::pair(osis::internals::create(o).unwrap(), first.offer()).unwrap();
    let other = a.offer_pairing(db).unwrap();
    assert!(matches!(drive(&net, other.accept(join.request())), Err(Error::Invalid(_))), "another offer's request");
    // an offer's link lasts while its `Offering` is kept
    assert_eq!(db.links().unwrap().len(), 1, "the open offer's");
    drop(first);
    assert_eq!(db.links().unwrap(), [], "ended with its offering");
    // revoking
    assert_eq!(a.revoke_node(db, b.actor(), RoleOpts::default()).unwrap(), []);
    assert_eq!(a.nodes(db).unwrap(), [AccountNode { node: db.actor(), role: Role::Admin }]);
    assert_eq!(dials(db, a.thing()).len(), 1, "the revoked node's entry gone, its own put back");
    assert_eq!(a.revoke_node(db, b.actor(), RoleOpts::default()).unwrap(), [], "no node of the account: nothing to do");
}

// notes/accounts.md Pairing: the offering node grants the new node only once it has come; an
// offer accepted whose node never dials writes nothing.
#[test]
fn an_accepted_offer_whose_node_never_comes_writes_nothing() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let (db, a, _) = person(&net, 1, &c);
    let o = opening(&net, 2, &c, Vec::new());
    let offering = a.offer_pairing(&db).unwrap();
    // the new node never finishes: it never dials
    let join = osis_account::pair(osis::internals::create(o).unwrap(), offering.offer()).unwrap();
    let mut accept = std::pin::pin!(offering.accept(join.request()));
    for _ in 0..3 {
        assert!(accept.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending());
        net.advance(3_600_000);
    }
    assert_eq!(a.nodes(&db).unwrap(), [AccountNode { node: db.actor(), role: Role::Admin }], "no node that never came");
}

// notes/accounts.md, spec/permissions.md §2, spec/links.md §2 Redeem: Bob redeems Alice's contact link: he reads
// her profile and records it, and its realm is her account. One redemption gives keys both ways:
// each grants the other a thing, and the grantee, told of it (a locator), reads it. The link was
// single use: it is listed no more.
#[test]
fn a_contact_link_lets_both_grant_each_other() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let (alice, aa, _) = person(&net, 1, &c);
    let (bob, ba, _) = person(&net, 2, &c);
    let p = aa.realm().profile(&alice).unwrap().unwrap();
    let mut w = alice.write();
    w.at(p, osis::core::NAME).set(&"Alice".to_string()).unwrap();
    w.commit().unwrap();
    let link = aa.realm().contact_link(&alice, None).unwrap();
    assert_eq!(alice.links().unwrap().len(), 1, "listed until redeemed");
    let who = drive(&net, ba.realm().add_contact(&bob, &link)).unwrap();
    assert_eq!(who, aa.actor());
    assert_eq!(ba.realm().profile_of(&bob, who).unwrap(), Some(p));
    assert_eq!(bob.at(p, osis::core::NAME).get().unwrap().as_deref(), Some("Alice"), "the profile read");
    net.run();
    for (from, fa, to, ta, name) in [(&bob, &ba, &alice, &aa, "for alice"), (&alice, &aa, &bob, &ba, "for bob")] {
        let t = make(from, fa, name);
        from.set_role(t, ta.actor(), crate::full(Role::Read), Default::default()).unwrap();
        drive(&net, to.redeem(&from.locator(t).unwrap(), ta.home())).unwrap();
        net.run();
        assert_eq!(to.at(t, osis::core::NAME).get().unwrap().as_deref(), Some(name), "told, the grantee reads");
    }
    assert!(alice.links().unwrap().is_empty(), "single use");
}

// notes/accounts.md Contacts: with another node of the redeemer's account connected, which reads the profile as
// soon as its account has joined and holds nothing of it, the redemption still waits for what names the realm.
#[test]
fn a_contact_is_added_beside_another_node_of_the_account() {
    let (net, c, (bob, ba, _), _phone) = paired();
    let (alice, aa, _) = person(&net, 3, &c);
    let link = aa.realm().contact_link(&alice, None).unwrap();
    let realm = ba.realm();
    let p = net.drive(bob.redeem(&link, ba.home())).0.unwrap();
    // Alice is slow from here on
    let slow = net.hold(|m| (m.from, m.to) == (2, 0));
    net.run();
    assert!(bob.aspects(p).unwrap().iter().all(|a| a.core()), "the profile has not come");
    let mut add = std::pin::pin!(realm.add_contact(&bob, &link));
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    assert!(add.as_mut().poll(&mut cx).is_pending());
    net.release(slow);
    assert_eq!(net.drive(add).0.unwrap(), aa.actor());
}

// notes/accounts.md Contacts: a link to anything else is told so, once what it gives has come.
#[test]
fn a_link_to_no_profile_is_no_contact_link() {
    let (net, c, (bob, ba, _), _phone) = paired();
    let (alice, aa, _) = person(&net, 3, &c);
    let link = alice.make_link(make(&alice, &aa, "a note"), Role::Read, aa.home(), Default::default()).unwrap();
    let (r, _) = net.drive(ba.realm().add_contact(&bob, &link));
    assert!(matches!(&r, Err(Error::Invalid(m)) if m.contains("names no realm")), "{r:?}");
}

// notes/accounts.md Contacts: Bob removes Alice as a contact: he leaves her profile, and reads it no more.
#[test]
fn a_removed_contact_is_left() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let (alice, aa, _) = person(&net, 1, &c);
    let (bob, ba, _) = person(&net, 2, &c);
    let link = aa.realm().contact_link(&alice, None).unwrap();
    let who = drive(&net, ba.realm().add_contact(&bob, &link)).unwrap();
    net.run();
    ba.realm().remove_contact(&bob, who).unwrap();
    net.run();
    assert_eq!(ba.realm().profile_of(&bob, who).unwrap(), None, "no longer recorded");
    let p = aa.realm().profile(&alice).unwrap().unwrap();
    assert!(!alice.at(p, osis::core::GRANTS).get().unwrap().unwrap_or_default().contains_key(&ba.actor()), "left, as Alice sees");
    assert!(bob.aspects(p).unwrap().is_empty());
}

// spec/links.md §1 Link, notes/accounts.md Minting: a link kept on the account's home is the account's:
// another node of it lists and ends it, and a node leaving its own grant on the target leaves
// the link to the account, which stays its admin.
#[test]
fn links_are_the_accounts() {
    let (net, _, first, b) = paired();
    let (db, a, _) = &first;
    let t = make(db, a, "linked");
    db.set_role(t, db.actor(), crate::full(Role::Admin), Default::default()).unwrap();
    db.make_link(t, Role::Read, a.home(), osis::LinkOpts::default()).unwrap();
    let link = db.links().unwrap()[0].actor().unwrap();
    db.set_role(t, db.actor(), None, RoleOpts::default()).unwrap();
    assert_eq!(db.links().unwrap().len(), 1, "the account's link stays");
    // the link's actor waits for whoever has its key: the home alone is waited on
    let account = a.home();
    drive(&net, synced(db, account));
    drive(&net, synced(&b, account));
    assert_eq!(b.links().unwrap().iter().map(|l| l.actor()).collect::<Vec<_>>(), [Some(link)], "listed on the other node");
    b.set_role(t, link, None, RoleOpts::default()).unwrap();
    assert!(b.links().unwrap().is_empty());
}

// notes/links.md, A revoked node keeps the seeds: revoking a node tells which of the account's links still work. By one of them the
// node joins again as itself, and by none once its role is revoked.
#[test]
fn a_revoked_node_joins_by_a_link_until_that_is_ended() {
    let (net, _, first, b) = paired();
    let (db, a, _) = &first;
    let t = make(db, a, "linked");
    let link = db.make_link(t, Role::Read, a.home(), osis::LinkOpts::default()).unwrap();
    drive(&net, synced(&b, a.home()));
    drive(&net, synced(&b, t));
    assert_eq!(b.links().unwrap().iter().map(|l| l.actor()).collect::<Vec<_>>(), [link.actor()], "it read the link too");
    net.expect(|_, k| k.kind == N::LostAccess);
    assert_eq!(a.revoke_node(db, b.actor(), RoleOpts::default()).unwrap(), std::slice::from_ref(&link));
    net.run();
    assert_eq!(b.role(t).unwrap_or(None), None);
    assert_eq!(drive(&net, b.redeem(&link, b.node_root())).unwrap(), t);
    net.run();
    let given = || db.at(t, osis::core::GRANTS).get().unwrap().unwrap_or_default().get(&b.actor()).map(|g| g.role);
    assert_eq!(given(), Some(Role::Read), "as itself, for all to see");
    db.set_role(t, link.actor().unwrap(), None, RoleOpts::default()).unwrap();
    db.set_role(t, b.actor(), None, RoleOpts::default()).unwrap();
    net.run();
    assert!(matches!(drive(&net, b.redeem(&link, b.node_root())), Err(Error::Invalid(_))));
    assert_eq!(given(), None);
}

// notes/tags.md: an account is a realm, and a realm minted with it as mint admin is marked and named, held from
// the account, administered through it, and keeps a revoked member's copy by default.
#[test]
fn a_realm_made_in_the_account() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let (db, a, _) = person(&net, 1, &c);
    assert!(db.at(a.thing(), REALM).get().unwrap().is_some(), "the account is a realm");
    let realm = Realm::make(&db, a.realm(), "Climbing").unwrap();
    assert_eq!(Realm::of(&db, realm.thing()).unwrap(), Some(realm));
    let r = realm.thing();
    assert!(db.at(r, REALM).get().unwrap().is_some());
    assert_eq!(db.at(r, osis::core::NAME).get().unwrap().as_deref(), Some("Climbing"));
    assert!(crate::holds(&db, a.home(), r) && crate::holds(&db, r, realm.home()));
    assert!(!crate::holds(&db, db.node_root(), realm.home()));
    assert_eq!(db.role(r).unwrap(), Some(Role::Admin), "through the account");
    assert!(db.at(r, osis::core::RETENTION).get().unwrap().unwrap().retain_copies);
}

// notes/accounts.md Revoking: a node revoking itself drops its own dial entries while it may
// still write the account, then its role (retaining a copy, read here).
#[test]
fn a_node_revoking_itself_drops_its_entries() {
    let (net, _, first, b) = paired();
    let (db, a, _) = &first;
    drive(&net, synced(&b, b.node_root()));
    assert_eq!(dials(&b, a.thing()).len(), 2, "each node's entry");
    net.advance(1_000);
    a.revoke_node(&b, b.actor(), RoleOpts { keep_copy: Some(true), ..RoleOpts::default() }).unwrap();
    assert!(!b.at(a.thing(), osis::core::GRANTS).get().unwrap().unwrap_or_default().contains_key(&b.actor()), "its role gone");
    assert_eq!(dials(&b, a.thing()).len(), 0, "its entry gone, with the others'");
    net.run();
    assert_eq!(dials(db, a.thing()).len(), 1, "the one left put its own back");
}

// notes/accounts.md Revoking, notes/client-port.md §3: a client kept on the account's home is the account's, so its keys
// change with the account's: what a revoked node writes as the client after the revoke holds at no other node.
#[test]
fn a_revoked_node_no_longer_acts_through_its_client() {
    let (net, _, first, b) = paired();
    let (db, a, _) = &first;
    let t = make(&b, a, "before");
    let (client, _) = osis::internals::client(&b, a.home(), None).unwrap();
    b.set_role(t, client, crate::full(Role::Write), Default::default()).unwrap();
    let mut w = b.write();
    w.act_as(client);
    w.at(t, osis::core::NAME).set(&"by the client".to_string()).unwrap();
    w.commit().unwrap();
    drive(&net, synced(&b, b.node_root()));
    drive(&net, synced(db, db.node_root()));
    assert_eq!(db.at(t, osis::core::NAME).get().unwrap().as_deref(), Some("by the client"));
    let bn = b.node_root();
    net.expect(move |n, k| n == bn && k.kind == N::LostAccess);
    a.revoke_node(db, b.actor(), RoleOpts { keep_copy: Some(true), ..RoleOpts::default() }).unwrap();
    let mut w = b.write();
    w.act_as(client);
    w.at(t, osis::core::NAME).set(&"after revoke".to_string()).unwrap();
    let _ = w.commit();
    // one run takes the write to db where the node administers the thing
    for _ in 0..2 {
        net.run();
    }
    assert_eq!(db.at(t, osis::core::NAME).get().unwrap().as_deref(), Some("by the client"), "the revoked node's write as the client holds nowhere else");
}

// notes/accounts.md Revoking: a node acts for the account it holds a grant on;
// revoked (erasing), it acts for none, at a client of it alike, live and after a restart, and it
// makes an account of its own.
#[test]
fn a_revoked_node_acts_for_no_account() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let first = person(&net, 1, &c);
    let (db, a, _) = &first;
    let o = opening(&net, 2, &c, Vec::new());
    let store = o.place.clone();
    let b = crate::join(&net, db, a, o);
    drive(&net, synced(&b, b.node_root()));
    // a client of b's, kept on its node root, so it outlives the revoke
    let (_, secret) = osis::internals::client(&b, b.node_root(), None).unwrap();
    let client = |net: &ManualNet, b: &Osis| {
        let addr = b.listen(&["peer://127.0.0.1:1"]).unwrap().remove(0);
        let mut app = osis::internals::Knobs::default();
        app.net = Some(net.clone());
        app.clock = Some(c.clone());
        drive(net, osis::internals::connect(&osis::Login::Client { at: addr, secret: secret.clone() }, app)).unwrap()
    };
    let cl = client(&net, &b);
    assert_eq!(Account::of(&b).unwrap(), Some(*a));
    assert_eq!(Account::of(&cl).unwrap(), None, "of which it reads nothing");
    let bn = b.node_root();
    net.expect(move |n, k| n == bn && k.kind == N::LostAccess);
    a.revoke_node(db, b.actor(), RoleOpts::default()).unwrap();
    // b learns its revoke from db (neither waits on A synced: it is b's no more)
    net.run();
    assert_eq!(Account::of(&b).unwrap(), None, "revoked");
    assert_eq!(Account::of(&cl).unwrap(), None, "at its client");
    cl.close();
    b.close();
    // reopened on a net of its own: the closed node's place on `net` keeps its key
    let net = ManualNet::new(c.clone());
    let mut o = opening(&net, 2, &c, Vec::new());
    o.place = store;
    let b = osis::internals::open(o).unwrap();
    assert_eq!(Account::of(&b).unwrap(), None, "after a restart");
    assert_eq!(Account::of(&client(&net, &b)).unwrap(), None, "at its client after a restart");
    let mine = Account::make(&b).unwrap();
    assert_ne!(mine, *a);
    assert_eq!(Account::of(&b).unwrap(), Some(mine));
    assert_eq!(mine.nodes(&b).unwrap(), [AccountNode { node: b.actor(), role: Role::Admin }]);
}

// notes/accounts.md: a node acts for the account while its grant on it gives
// write or admin, as `nodes` counts it: from pairing on (before it syncs), until it is lowered to read.
#[test]
fn a_node_acts_for_the_account_while_it_may_write() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let first = person(&net, 1, &c);
    let (db, a, _) = &first;
    let o = opening(&net, 2, &c, Vec::new());
    let b = crate::join(&net, db, a, o);
    assert_eq!(Account::of(&b).unwrap(), Some(*a), "paired, before it syncs");
    drive(&net, synced(&b, b.node_root()));
    net.advance(1_000);
    db.set_role(a.thing(), b.actor(), crate::full(Role::Read), RoleOpts::default()).unwrap();
    net.run();
    drive(&net, synced(&b, b.node_root()));
    assert_eq!(b.at(a.thing(), osis::core::GRANTS).get().unwrap().unwrap_or_default().get(&b.actor()).map(|g| g.role), Some(Role::Read), "b reads A still");
    assert_eq!(Account::of(&b).unwrap(), None, "lowered to read");
    assert_eq!(a.nodes(db).unwrap(), [AccountNode { node: db.actor(), role: Role::Admin }], "not one of A's nodes");
    let mine = Account::make(&b).unwrap();
    assert_eq!(Account::of(&b).unwrap(), Some(mine));
}

// Honest flows notify nothing: a contact link redeemed and a node paired, with nothing failing.
#[test]
fn a_contact_link_and_a_pairing_notify_nothing() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let (alice, aa, _) = person(&net, 1, &c);
    let (bob, ba, _) = person(&net, 2, &c);
    let link = aa.realm().contact_link(&alice, None).unwrap();
    drive(&net, ba.realm().add_contact(&bob, &link)).unwrap();
    net.run();
    let o = opening(&net, 3, &c, Vec::new());
    let b = crate::join(&net, &alice, &aa, o);
    drive(&net, synced(&b, b.node_root()));
}

// notes/accounts.md Minting: an account whose making was cut short at any durable write is finished by making it again: one
// home, held by the account alone, and the node's dial entry on the account and its profile.
#[test]
fn an_account_cut_short_is_finished_by_making_it_again() {
    use osis::internals::{Fault, Faults};
    for n in 0.. {
        let c = clock();
        let faults = Faults::new();
        let store = osis::internals::faulty_store(faults.clone());
        let on = || {
            let mut o = opening(&ManualNet::new(c.clone()), 1, &c, Vec::new());
            o.place = osis::internals::Place::Memory(store.clone());
            o
        };
        let db = osis::internals::create(on()).unwrap();
        faults.at(n, Fault::Crash);
        let whole = Account::make(&db).is_ok();
        db.close();
        faults.revive();
        let db = osis::internals::open(on()).unwrap();
        let a = match Account::of(&db).unwrap() {
            Some(a) => a,
            None => Account::make(&db).unwrap(),
        };
        let held = db.at(db.node_root(), osis::core::HOLDS).get().unwrap().unwrap();
        assert_eq!(held.into_iter().map(|r| r.tid()).collect::<Vec<_>>(), [a.thing()], "cut at write {n}: the node root holds the account alone");
        assert!(crate::holds(&db, a.thing(), a.home()));
        for t in [a.thing(), a.realm().profile(&db).unwrap().unwrap()] {
            assert_eq!(dials(&db, t).len(), 1, "cut at write {n}: the dial entry");
        }
        if whole {
            return;
        }
    }
}

// notes/accounts.md Revoking: a node that is the account's last admin is refused before anything is written.
#[test]
fn the_last_admin_node_revoking_itself_changes_nothing() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let (db, a, _) = person(&net, 1, &c);
    let r = a.revoke_node(&db, db.actor(), RoleOpts::default());
    assert_eq!(r, Err(Error::LeavesNoAdmin(a.thing())));
    assert_eq!(dials(&db, a.thing()).len(), 1, "its entry stays");
    assert!(db.at(db.node_root(), osis::internals::core_types::DIAL_ON).get().unwrap().is_some_and(|d| !d.is_empty()), "and is kept on");
}

// notes/accounts.md Revoking: a revoke cut short after the role went is finished by revoking again.
#[test]
fn a_revoke_cut_short_is_finished_by_revoking_again() {
    let (net, _, first, b) = paired();
    let (db, a, _) = &first;
    drive(&net, synced(db, db.node_root()));
    assert_eq!(dials(db, a.thing()).len(), 2);
    db.set_role(a.thing(), b.actor(), None, RoleOpts::default()).unwrap();
    a.revoke_node(db, b.actor(), RoleOpts::default()).unwrap();
    assert_eq!(dials(db, a.thing()).len(), 1, "the revoked node's entry gone");
}

// notes/accounts.md Contacts: one's own contact link makes nobody a contact.
#[test]
fn ones_own_contact_link_is_refused() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let (db, a, _) = person(&net, 1, &c);
    let link = a.realm().contact_link(&db, None).unwrap();
    assert!(matches!(drive(&net, a.realm().add_contact(&db, &link)), Err(Error::Invalid(_))));
    assert_eq!(a.realm().profile_of(&db, a.actor()).unwrap(), None);
    assert_eq!(db.links().unwrap().len(), 1, "not used up");
}
