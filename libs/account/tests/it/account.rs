use crate::{clock, drive, opening, paired, person};
use osis::internals::ManualNet;
use osis::internals::core_types::NotificationKind as N;
use osis::{Error, GrantOpts, Osis, Role, SetRoleOpts, SyncScope, Tid, Weak};
use osis_account::schema::{OF, REALM};
use osis_account::{Account, AccountNode, Realm};

/// The nodes with a dial entry on `t` at `db` (spec/sync-set.md §1).
fn dials(db: &Osis, t: Tid) -> Vec<Weak> {
    db.at(t, osis::core::DIAL).get().unwrap().unwrap_or_default().into_keys().collect()
}

/// A thing minted with the account as admin and held from its `holds.0`, named `name`.
fn make(db: &Osis, a: &Account, name: &str) -> Tid {
    let mut w = db.write();
    let t = w.create(a.thing(), None).unwrap();
    w.hold(a.thing(), t).unwrap();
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
    assert_ne!(a.thing(), db.node(), "the account is not the node");
    assert_eq!(db.settings_thing().unwrap(), Some(a.thing()));
    assert_eq!(a.nodes(&db).unwrap(), [AccountNode { node: db.node(), role: Role::Admin }]);
    let p = a.realm().profile(&db).unwrap().expect("a profile");
    assert_eq!(db.at(p, OF).get().unwrap(), Some(Weak(a.thing())));
    assert!(!db.grants(p).unwrap().contains_key(&Tid::PUBLIC), "the profile is not public");
    let key = dials(&db, a.thing());
    assert_eq!(key.len(), 1, "its entry on the account");
    assert_eq!(dials(&db, p), key, "and on the profile");
    assert!(matches!(Account::make(&db), Err(Error::Invalid(_))), "one account per node");
    // its other holders of write are no nodes of it: a realm, a client's thing
    let r = Realm::make(&db, a.realm(), "a realm").unwrap();
    let (client, _) = db.add_client(a.thing(), None).unwrap();
    for h in [r.thing(), client] {
        db.grant(a.thing(), h, Role::Write, GrantOpts::default()).unwrap();
    }
    assert_eq!(a.nodes(&db).unwrap(), [AccountNode { node: db.node(), role: Role::Admin }], "the node alone");
    let bare = osis::internals::create(opening(&net, 2, &c, Vec::new())).unwrap();
    assert_eq!(Account::of(&bare).unwrap(), None);
}

// notes/accounts.md Pairing and Removing: a paired node, configured to dial nothing, reaches
// the pairer by the offer's dial hints; it acts for the account, both are its admin nodes, what one
// makes for the account reaches the other both ways; a removed node is its node no more, its dial
// entries gone. A request to another offer pairs nothing.
#[test]
fn pairing_and_removing_a_node() {
    let (net, c, first, b) = paired();
    let (db, a, _) = &first;
    assert_eq!(Account::of(&b).unwrap(), Some(*a));
    // the offer's link ended
    assert_eq!(db.links().unwrap(), []);
    let mut nodes = a.nodes(db).unwrap();
    nodes.sort_by_key(|n| n.node);
    let mut want = vec![AccountNode { node: db.node(), role: Role::Admin }, AccountNode { node: b.node(), role: Role::Admin }];
    want.sort_by_key(|n| n.node);
    assert_eq!(nodes, want);
    let mut there = a.nodes(&b).unwrap();
    there.sort_by_key(|n| n.node);
    assert_eq!(there, want, "alike at the paired node");
    let t = make(db, a, "from the first");
    drive(&net, db.wait_synced(SyncScope::All)).unwrap();
    drive(&net, b.wait_synced(SyncScope::All)).unwrap();
    assert_eq!(b.at(t, osis::core::NAME).get().unwrap().as_deref(), Some("from the first"));
    let u = make(&b, a, "from the second");
    drive(&net, b.wait_synced(SyncScope::All)).unwrap();
    drive(&net, db.wait_synced(SyncScope::All)).unwrap();
    assert_eq!(db.at(u, osis::core::NAME).get().unwrap().as_deref(), Some("from the second"));
    assert_eq!(dials(db, a.thing()).len(), 2, "each node's entry");
    // an offer pairs only the node that took it
    let o = opening(&net, 3, &c, Vec::new());
    let first = a.offer_pairing(db).unwrap();
    let join = osis_account::pair(o.store, first.offer(), o.cfg).unwrap();
    let other = a.offer_pairing(db).unwrap();
    assert!(matches!(drive(&net, other.accept(join.request())), Err(Error::Invalid(_))), "another offer's request");
    // an offer's link lasts while its `Offering` is kept
    assert_eq!(db.links().unwrap().len(), 1, "the open offer's");
    drop(first);
    assert_eq!(db.links().unwrap(), [], "ended with its offering");
    // removing
    assert_eq!(a.remove_node(db, b.node(), SetRoleOpts::default()).unwrap(), []);
    assert_eq!(a.nodes(db).unwrap(), [AccountNode { node: db.node(), role: Role::Admin }]);
    assert_eq!(dials(db, a.thing()).len(), 1, "the removed node's entry gone");
    assert_eq!(a.remove_node(db, b.node(), SetRoleOpts::default()).unwrap(), [], "no node of the account: nothing to do");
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
    let join = osis_account::pair(o.store, offering.offer(), o.cfg).unwrap();
    let mut accept = std::pin::pin!(offering.accept(join.request()));
    for _ in 0..3 {
        assert!(accept.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending());
        net.advance(3_600_000);
    }
    assert_eq!(a.nodes(&db).unwrap(), [AccountNode { node: db.node(), role: Role::Admin }], "no node that never came");
}

// notes/keys-holders.md, spec/permissions.md §2, spec/links.md §2 Redeem: Bob redeems Alice's contact link: he reads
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
    assert_eq!(aa.realm().contact_links(&alice).unwrap().len(), 1, "listed until redeemed");
    let who = drive(&net, ba.realm().add_contact(&bob, &link)).unwrap();
    assert_eq!(who, aa.thing());
    assert_eq!(ba.realm().profile_of(&bob, who).unwrap(), Some(p));
    assert_eq!(bob.at(p, osis::core::NAME).get().unwrap().as_deref(), Some("Alice"), "the profile read");
    net.run();
    for (from, fa, to, ta, name) in [(&bob, &ba, &alice, &aa, "for alice"), (&alice, &aa, &bob, &ba, "for bob")] {
        let t = make(from, fa, name);
        from.grant(t, ta.thing(), Role::Read, GrantOpts::default()).unwrap();
        drive(&net, to.redeem(&from.locator(t).unwrap(), ta.thing())).unwrap();
        net.run();
        assert_eq!(to.at(t, osis::core::NAME).get().unwrap().as_deref(), Some(name), "told, the grantee reads");
    }
    assert!(aa.realm().contact_links(&alice).unwrap().is_empty(), "single use");
}

// notes/keys-holders.md (grant-time staleness): Bob removes Alice as a contact: he leaves the
// link's thing and the profile, so he reads nothing Alice holds a role on, and a grant to her
// fails `UnknownKeys` though he still holds keys of hers.
#[test]
fn a_removed_contact_is_granted_nothing() {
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
    let t = make(&bob, &ba, "for alice");
    assert!(matches!(bob.grant(t, who, Role::Read, GrantOpts::default()), Err(Error::UnknownKeys { .. })));
}

// spec/links.md §1 Link, notes/accounts.md Minting: a link made with the account as admin is the account's:
// another node of it lists and ends it, and a node leaving its own grant on the target leaves
// the link to the account, which stays its admin.
#[test]
fn links_are_the_accounts() {
    let (net, _, first, b) = paired();
    let (db, a, _) = &first;
    let t = make(db, a, "linked");
    db.grant(t, db.node(), Role::Admin, GrantOpts::default()).unwrap();
    db.make_link(t, Role::Read, a.thing(), osis::LinkOpts::default()).unwrap();
    let id = db.links().unwrap()[0].id;
    db.leave(db.node(), t, SetRoleOpts::default()).unwrap();
    assert_eq!(db.links().unwrap().len(), 1, "the account's link stays");
    // the link's thing waits for its key's holder: the account alone is waited on
    let account = SyncScope::Thing(a.thing());
    drive(&net, db.wait_synced(account)).unwrap();
    drive(&net, b.wait_synced(account)).unwrap();
    assert_eq!(b.links().unwrap().iter().map(|l| l.id).collect::<Vec<_>>(), [id], "listed on the other node");
    b.end_link(id).unwrap();
    assert!(b.links().unwrap().is_empty());
}

// notes/realms.md: an account is a realm, and a realm minted with it as mint admin is marked and named, held from
// the account, administered through it, and keeps a removed member's copy by default.
#[test]
fn a_realm_made_in_the_account() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let (db, a, _) = person(&net, 1, &c);
    assert!(db.at(a.thing(), REALM).get().unwrap().is_some(), "the account is a realm");
    let r = Realm::make(&db, a.realm(), "Climbing").unwrap().thing();
    assert!(db.at(r, REALM).get().unwrap().is_some());
    assert_eq!(db.at(r, osis::core::NAME).get().unwrap().as_deref(), Some("Climbing"));
    assert!(db.holds(a.thing(), r).unwrap());
    assert_eq!(db.role_on(r).unwrap(), Some(Role::Admin), "through the account");
    assert!(db.at(r, osis::core::RETENTION).get().unwrap().unwrap().retain_copies);
}

// notes/accounts.md Removing: a node removing itself drops its own dial entries while it may
// still write the account, then its role (retaining a copy, read here).
#[test]
fn a_node_removing_itself_drops_its_entries() {
    let (net, _, first, b) = paired();
    let (db, a, _) = &first;
    drive(&net, b.wait_synced(SyncScope::All)).unwrap();
    assert_eq!(dials(&b, a.thing()).len(), 2, "each node's entry");
    a.remove_node(&b, b.node(), SetRoleOpts { retain_copy: Some(true), ..SetRoleOpts::default() }).unwrap();
    assert!(!b.grants(a.thing()).unwrap().contains_key(&b.node()), "its role gone");
    assert_eq!(dials(&b, a.thing()), [Weak(db.node())], "its entry gone");
}

// notes/accounts.md Removing, notes/client-port.md §3: a client's thing is the account's
// (`add_client` with the account as admin), so a removed node no longer acts for the account
// through its client: what it writes as the client after the removal holds at no other node.
// Minting the thing writes its keys and steps, so naming the account takes administering it: a
// node lowered to writing the account is told so up front (`Permission` on the account).
#[test]
fn a_removed_node_no_longer_acts_through_its_client() {
    let (net, _, first, b) = paired();
    let (db, a, _) = &first;
    let t = make(&b, a, "before");
    let (client, _) = b.add_client(a.thing(), None).unwrap();
    b.grant(t, client, Role::Write, GrantOpts::default()).unwrap();
    let mut w = b.write();
    w.act_as(client).at(t, osis::core::NAME).set(&"by the client".to_string()).unwrap();
    w.commit().unwrap();
    drive(&net, b.wait_synced(SyncScope::All)).unwrap();
    drive(&net, db.wait_synced(SyncScope::All)).unwrap();
    assert_eq!(db.at(t, osis::core::NAME).get().unwrap().as_deref(), Some("by the client"));
    db.set_role(a.thing(), b.node(), Some(Role::Write), SetRoleOpts::default()).unwrap();
    drive(&net, db.wait_synced(SyncScope::All)).unwrap();
    drive(&net, b.wait_synced(SyncScope::All)).unwrap();
    let r = b.add_client(a.thing(), None);
    assert!(matches!(r, Err(Error::Permission { tid, needs: Role::Admin }) if tid == a.thing()), "{r:?}");
    assert_eq!(b.clients().unwrap().len(), 1, "no new entry");
    let bn = b.node();
    net.expect(move |n, k| n == bn && matches!(k, N::LostAccess(_)));
    a.remove_node(db, b.node(), SetRoleOpts { retain_copy: Some(true), ..SetRoleOpts::default() }).unwrap();
    let mut w = b.write();
    w.act_as(client).at(t, osis::core::NAME).set(&"after removal".to_string()).unwrap();
    let _ = w.commit();
    // one run takes the write to db where the node administers the thing
    for _ in 0..2 {
        net.run();
    }
    assert_eq!(db.at(t, osis::core::NAME).get().unwrap().as_deref(), Some("by the client"), "the removed node's write as the client holds nowhere else");
}

// notes/accounts.md Removing: a node acts for the account its node thing holds a grant on;
// removed (erasing), it acts for none, at a client of it alike, live and after a restart, and it
// makes an account of its own.
#[test]
fn a_removed_node_acts_for_no_account() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let first = person(&net, 1, &c);
    let (db, a, _) = &first;
    let o = opening(&net, 2, &c, Vec::new());
    let store = o.store.clone();
    let b = crate::join(&net, db, a, o);
    drive(&net, b.wait_synced(SyncScope::All)).unwrap();
    // a client of b's (its thing b's node thing's, so it outlives the removal) reads as b
    let (_, secret) = b.add_client(b.node(), None).unwrap();
    let client = |net: &ManualNet, b: &Osis| {
        let addr = b.listen(&["peer://127.0.0.1:1".parse().unwrap()]).unwrap().remove(0);
        let mut app = osis::AppConfig::default();
        app.internals.net = Some(net.clone());
        app.internals.clock = Some(c.clone());
        drive(net, Osis::connect(&[osis::NodeLogin { addr, secret: secret.clone() }], app)).unwrap()
    };
    let cl = client(&net, &b);
    assert_eq!(Account::of(&b).unwrap(), Some(*a));
    assert_eq!(Account::of(&cl).unwrap(), Some(*a), "at its client");
    let bn = b.node();
    net.expect(move |n, k| n == bn && matches!(k, N::LostAccess(_)));
    a.remove_node(db, b.node(), SetRoleOpts::default()).unwrap();
    // b learns its removal from db (neither waits on A synced: it is b's no more)
    net.run();
    assert_eq!(Account::of(&b).unwrap(), None, "removed");
    assert_eq!(Account::of(&cl).unwrap(), None, "at its client");
    assert!(matches!(cl.close().unwrap(), osis::Close::Closed));
    assert!(matches!(b.close().unwrap(), osis::Close::Closed), "closed for the restart");
    // reopened on a net of its own: the closed node's place on `net` keeps its key
    let net = ManualNet::new(c.clone());
    let mut o = opening(&net, 2, &c, Vec::new());
    o.store = store;
    let b = osis::internals::open(o).unwrap();
    assert_eq!(Account::of(&b).unwrap(), None, "after a restart");
    assert_eq!(Account::of(&client(&net, &b)).unwrap(), None, "at its client after a restart");
    let mine = Account::make(&b).unwrap();
    assert_ne!(mine, *a);
    assert_eq!(Account::of(&b).unwrap(), Some(mine));
    assert_eq!(mine.nodes(&b).unwrap(), [AccountNode { node: b.node(), role: Role::Admin }]);
}

// notes/accounts.md: a node acts for the account while its node thing's grant on it gives
// write or admin, as `nodes` counts it: from pairing on (before it syncs), until a timed grant's
// `until` passes, or until it is lowered to read.
#[test]
fn a_node_acts_for_the_account_while_it_may_write() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let first = person(&net, 1, &c);
    let (db, a, _) = &first;
    let o = opening(&net, 2, &c, Vec::new());
    let b = crate::join(&net, db, a, o);
    assert_eq!(Account::of(&b).unwrap(), Some(*a), "paired, before it syncs");
    drive(&net, b.wait_synced(SyncScope::All)).unwrap();
    // far beyond what the syncs below run the clock on
    let until = osis::Time(db.now().unwrap().0 + 30 * 86_400_000);
    db.grant(a.thing(), b.node(), Role::Admin, GrantOpts { until: Some(until), retain_copy: Some(true), ..Default::default() }).unwrap();
    net.run();
    drive(&net, b.wait_synced(SyncScope::All)).unwrap();
    assert_eq!(b.grants(a.thing()).unwrap().get(&b.node()).and_then(|g| g.until), Some(until), "b holds the timed grant");
    assert_eq!(Account::of(&b).unwrap(), Some(*a), "before its end");
    // its role ends: it loses access, and its dial entries there fall (issues/honest-runs-notify.md)
    let bn = b.node();
    net.expect(move |n, k| n == bn && matches!(k, N::LostAccess(_) | N::OwnWriteInvalid(_)));
    net.advance(until.0 - b.now().unwrap().0);
    assert_eq!(Account::of(&b).unwrap(), None, "its end passed, nothing written");
    assert_eq!(a.nodes(db).unwrap(), [AccountNode { node: db.node(), role: Role::Admin }]);

    let c = clock();
    let net = ManualNet::new(c.clone());
    let first = person(&net, 1, &c);
    let (db, a, _) = &first;
    let b = crate::pair(&net, &first, 2, &c);
    db.set_role(a.thing(), b.node(), Some(Role::Read), SetRoleOpts::default()).unwrap();
    net.run();
    drive(&net, b.wait_synced(SyncScope::All)).unwrap();
    assert_eq!(b.grants(a.thing()).unwrap().get(&b.node()).map(|g| g.role), Some(Role::Read), "b reads A still");
    assert_eq!(Account::of(&b).unwrap(), None, "lowered to read");
    assert_eq!(a.nodes(db).unwrap(), [AccountNode { node: db.node(), role: Role::Admin }], "not one of A's nodes");
    let mine = Account::make(&b).unwrap();
    assert_eq!(Account::of(&b).unwrap(), Some(mine));
}

/// The durable commits `e` holds beyond `before`, in order: each one's kind, author and (thing,
/// aspect) entries, the node thing named so, the other things by first appearance.
/// Left out: the realm's own aspects
/// (schema/realm.osis), which the harness does not write, and a commit of dial entries alone,
/// which a node writes once it listens (a harness node never does). Then the value each written
/// aspect ends with, its things named so, but those carrying keys, times or a writer's id (keys,
/// secrets, sync, created).
fn layout(e: &mut osis::internals::engine::Engine, before: &[osis::internals::RawCommitId]) -> Vec<String> {
    let mut names: std::collections::BTreeMap<Tid, String> = [(e.tid(), "node".to_string())].into();
    let mut valued = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    let mut name = |t: Tid| {
        let n = names.len() - 1;
        names.entry(t).or_insert_with(|| format!("t{n}")).clone()
    };
    for id in e.commit_ids().into_iter().filter(|id| !before.contains(id)) {
        let v = osis::internals::engine::engine::View::of(&e.header(&id).unwrap(), None);
        let author = name(v.author);
        if v.aspects.iter().all(|a| a.ak.as_str() == "dial.0") {
            continue;
        }
        let entries: Vec<String> = v.aspects.iter().filter(|a| !a.ak.as_str().starts_with("realm:")).map(|a| format!("{} {}", name(a.tid), a.ak.as_str())).collect();
        out.push(format!("{:?} by {author}: {}", v.kind, entries.join(", ")));
        let keyed = ["keys.0", "secrets.0", "created.0", "dial.0"];
        valued.extend(v.aspects.iter().filter(|a| !keyed.contains(&a.ak.as_str()) && !a.ak.as_str().starts_with("realm:")).map(|a| (name(a.tid), a.tid, a.ak.clone())));
    }
    for (n, t, ak) in valued {
        out.push(format!("{n} {} = {}", ak.as_str(), e.get(&t, &ak).unwrap().map_or("none".to_string(), |v| shown(&v, &names))));
    }
    out
}

/// `v` with its things named as `names` names them, a map's and a set's entries in the order of
/// their text (a thing's id is random: its order is no part of the layout).
fn shown(v: &osis::Value, names: &std::collections::BTreeMap<Tid, String>) -> String {
    use osis::Value as V;
    let tid = |t: &Tid| names.get(t).cloned().unwrap_or_else(|| format!("{t:?}"));
    let sorted = |mut e: Vec<String>| {
        e.sort();
        e.join(", ")
    };
    match v {
        V::Strong(t) => format!("Strong({})", tid(t)),
        V::Weak(t) => format!("Weak({})", tid(t)),
        V::Enum(c, p) => format!("Enum({c}, {})", p.as_ref().map_or("-".to_string(), |p| shown(p, names))),
        V::Map(m) => format!("{{{}}}", sorted(m.iter().map(|(k, v)| format!("{}: {}", shown(k, names), shown(v, names))).collect())),
        V::Set(s) => format!("Set{{{}}}", sorted(s.iter().map(|v| shown(v, names)).collect())),
        V::List(l) => format!("[{}]", l.iter().map(|v| shown(v, names)).collect::<Vec<_>>().join(", ")),
        other => format!("{other:?}"),
    }
}

// The engine harness's account (osis_engine::local_peer::make_account, which the engine, sync and
// sim tests make theirs with) is laid out as `Account::make`'s, commit for commit: a change to
// either moves both.
#[test]
fn harness_account_is_laid_out_as_the_librarys() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let db = osis::internals::create(opening(&net, 1, &c, Vec::new())).unwrap();
    let before = osis::internals::with_engine(&db, |e| e.commit_ids());
    Account::make(&db).unwrap();
    let lib = osis::internals::with_engine(&db, |e| layout(e, &before));
    let mut p = osis::internals::engine::local_peer::Peer::new(1, osis::Time(crate::T0)).unwrap();
    let before = p.engine.commit_ids();
    osis::internals::engine::local_peer::make_account(&mut p.engine).unwrap();
    let harness = layout(&mut p.engine, &before);
    assert_eq!(harness, lib, "the harness's account against the library's");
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
    drive(&net, b.wait_synced(SyncScope::All)).unwrap();
}
