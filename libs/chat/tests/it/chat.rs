use super::*;
use osis::core::RETENTION;
use osis::{Body, Commit, CommitFrom, CommitId, CommitQuery, Error, History, LinkOpts, PurgeBy, Role, Tid};
use osis_chat::schema::{self, Deletes, EditMode, MSG, SETTINGS};
use osis_chat::*;

fn msg(text: &str) -> schema::Message {
    schema::Message { text: text.into(), name: Some("me".into()), reply_to: None }
}

fn post(db: &Osis, c: Tid, text: &str) -> CommitId {
    send(db, c, &msg(text)).unwrap()
}

fn text(b: &Body<schema::Message>) -> String {
    match b {
        Body::Held(Some(m)) => m.text.clone(),
        b => format!("{b:?}"),
    }
}

/// Each version of message `id`, oldest first, as its text.
fn versions(db: &Osis, c: Tid, id: CommitId) -> Vec<String> {
    let q = CommitQuery { from: CommitFrom::Newest, ..Default::default() };
    let mut v: Vec<String> = db.at(c, MSG).versions(id, &q).unwrap().commits.iter().map(|k| text(&k.at(c, MSG).unwrap().body)).collect();
    v.reverse();
    v
}

/// Message `id` as listed: its newest text, and whether it reads edited.
fn shown(db: &Osis, c: Tid, id: CommitId) -> (String, bool) {
    let k: Commit = db.at(c, MSG).commit(id).unwrap().unwrap();
    let p = k.at(c, MSG).unwrap();
    (text(&p.body), p.edited.is_some())
}

// notes/chat.md Create, spec/history.md §9 (a write is one commit), spec/history.md §3 (The
// setting), spec/keys.md §2: a chat is one commit holding its record, its settings, its
// `retention^.0` (messages kept for good, the disappearing expiry, replacements refused when
// editing is off, the retain default) and its holder's strong; minted with its holder, its key derived from the holder's until its
// first grant gives it one of its own; this account its admin.
#[test]
fn create_is_one_whole_commit() {
    let db = node(1, &clock());
    let a = osis_account::Account::make(&db).unwrap().thing();
    let day = std::time::Duration::from_secs(86_400);
    let n = commits(&db);
    let c = create(&db, &Options { name: "room".into(), purge_by: PurgeBy::Admin, edit: None, disappear: Some(day), retain_copies: false }, a).unwrap();
    assert_eq!(commits(&db), n + 1, "one commit");
    let keys = |db: &Osis, c: Tid| db.engine(|e| e.commit_ids().iter().filter_map(|x| e.header(x)).any(|h| h.aspects.iter().any(|a| a.tid == c && a.ak.as_str() == "keys.0")));
    assert!(!keys(&db, c), "its key derived until shared");
    assert_eq!(db.role_on(c).unwrap(), Some(Role::Admin));
    let s = db.at(c, SETTINGS).get().unwrap().unwrap();
    assert_eq!((s.name.as_str(), s.purge), ("room", Some(Deletes::Admins)));
    let r = db.at(c, RETENTION).get().unwrap().unwrap();
    let e = &r.rules[&MSG.name()];
    assert_eq!((e.history, e.expires, e.refuse_replace, r.retain_copies), (Some(History::Forever), Some(day), true, false));
    let d = create(&db, &Options::default(), db.node()).unwrap();
    let r = db.at(d, RETENTION).get().unwrap().unwrap();
    let e = &r.rules[&MSG.name()];
    assert_eq!((e.expires, e.refuse_replace, r.retain_copies), (None, false, true), "the defaults");
    assert_eq!(db.at(d, SETTINGS).get().unwrap().unwrap().purge, None, "author or admin");
    let other = node(2, &clock());
    deliver(&other, &db);
    db.grant(c, other.author(), Role::Read, Default::default()).unwrap();
    assert!(keys(&db, c), "its first grant gives it its keys");
}

// notes/chat.md Edit, spec/validity.md §2: an edit keeps the message's id and reads its
// newest text, marked edited; by default (`EditMode::Purge`) the old text is purged in the same
// commit, under `Keep` it stays as a version; with editing off the edit is `Invalid`.
#[test]
fn edit_modes() {
    let db = node(1, &clock());
    for mode in [Some(EditMode::Purge), Some(EditMode::Keep), None] {
        let c = create(&db, &Options { edit: mode.clone(), ..Options::default() }, db.node()).unwrap();
        let id = post(&db, c, "first");
        if mode.is_none() {
            assert!(matches!(edit(&db, c, id, "second"), Err(Error::Invalid(_))));
            assert_eq!(shown(&db, c, id), ("first".into(), false));
            continue;
        }
        edit(&db, c, id, "second").unwrap();
        assert_eq!(shown(&db, c, id), ("second".into(), true), "{mode:?}");
        let k = db.at(c, MSG).commit(id).unwrap().unwrap();
        let m = match k.at(c, MSG).unwrap().body {
            Body::Held(Some(m)) => m,
            b => panic!("{b:?}"),
        };
        assert_eq!(m.name.as_deref(), Some("me"), "the name kept");
        let v = versions(&db, c, id);
        match mode {
            Some(EditMode::Purge) => assert!(v.len() == 2 && v[0].starts_with("Purged") && v[1] == "second", "{v:?}"),
            _ => assert_eq!(v, ["first", "second"]),
        }
    }
}

// notes/chat.md Edit, spec/history.md §2 (the right; a delta's purge-by names who may purge it): an edit is of one's own message only
// (another's is `Invalid`); a writer the purge set does not let purge (`Admin`) edits all the same
// and the old text stays; where it does (author or admin), the old text goes. Bob's node is
// Alice's chat's writer, commits carried by hand.
#[test]
fn edit_is_own_and_purges_as_the_set_lets() {
    let c0 = clock();
    let (alice, bob) = (node(1, &c0), node(2, &c0));
    deliver(&bob, &alice);
    for (purge_by, gone) in [(PurgeBy::Admin, false), (PurgeBy::AuthorOrAdmin, true)] {
        let c = create(&alice, &Options { purge_by, ..Options::default() }, alice.node()).unwrap();
        alice.grant(c, bob.author(), Role::Write, Default::default()).unwrap();
        // alice hands bob the channel's locator, which he redeems (a grant tells nobody:
        // interim (notes/representation.md Build order): was First entry)
        let link = alice.engine(|e| e.locator(&c, Vec::new())).unwrap();
        bob.engine(|e| e.follow_locator(&link)).unwrap();
        { let mut w = bob.write(); w.hold(bob.node(), c).unwrap(); w.commit().unwrap(); }
        let hers = post(&alice, c, "hers");
        deliver(&alice, &bob);
        // what came while the channel's key was still derived, which bob could not open, again now he holds
        // it (sync pulls a thing anew as it enters)
        deliver(&alice, &bob);
        assert!(matches!(edit(&bob, c, hers, "forged"), Err(Error::Invalid(_))), "another's message");
        let his = post(&bob, c, "first");
        edit(&bob, c, his, "second").unwrap();
        assert_eq!(shown(&bob, c, his), ("second".into(), true));
        let v = versions(&bob, c, his);
        assert_eq!(v[0].starts_with("Purged"), gone, "{purge_by:?}: {v:?}");
    }
}

// notes/chat.md Read: `since` goes by arrival at this node, not by stamp: a post made offline,
// stamped before what the reader has seen, comes after the cursor; an edit comes as its message
// again, with its new text; nothing new reads as nothing; `n` bounds a read and `more` says
// there is more. A cursor's text reads back; other text is `Invalid`.
#[test]
fn since_goes_by_arrival() {
    let c0 = clock();
    let (alice, bob) = (node(1, &c0), node(2, &c0));
    deliver(&bob, &alice);
    let c = create(&alice, &Options::default(), alice.node()).unwrap();
    alice.grant(c, bob.author(), Role::Write, Default::default()).unwrap();
    // bob holds the chat: he writes only what he holds (spec/sync-set.md §2 Writing)
    let mut w = bob.write();
    w.hold(bob.node(), c).unwrap();
    w.commit().unwrap();
    // its record arriving ends a pass of its unit at once, bob having no peer (spec/sync-status.md
    // §1), before its grant: its settings, dropped then, come with the next delivery
    deliver(&alice, &bob);
    deliver(&alice, &bob);
    c0.advance(10);
    let late = post(&bob, c, "made offline");
    c0.advance(10);
    let first = post(&alice, c, "first");
    let r = since(&alice, c, None, 10).unwrap();
    assert_eq!(r.messages.iter().map(|k| k.stamp.id).collect::<Vec<_>>(), [first]);
    let cur = r.cursor.unwrap();
    assert_eq!(cur.to_string().parse::<Cursor>().unwrap(), cur);
    assert!(matches!("x".parse::<Cursor>(), Err(Error::Invalid(_))));
    assert_eq!(since(&alice, c, Some(&cur), 10).unwrap().messages, [], "nothing new");
    c0.advance(10);
    deliver(&bob, &alice);
    let r = since(&alice, c, Some(&cur), 10).unwrap();
    assert_eq!(r.messages.iter().map(|k| k.stamp.id).collect::<Vec<_>>(), [late], "arrived after the cursor");
    let cur = r.cursor.unwrap();
    c0.advance(10);
    edit(&alice, c, first, "edited").unwrap();
    let second = post(&alice, c, "second");
    let r = since(&alice, c, Some(&cur), 1).unwrap();
    assert_eq!(r.messages.iter().map(|k| (k.stamp.id, text(&k.at(c, MSG).unwrap().body))).collect::<Vec<_>>(), [(first, "edited".into())], "an edit is its message again");
    assert!(r.more);
    let r = since(&alice, c, r.cursor.as_ref(), 10).unwrap();
    assert_eq!(r.messages.iter().map(|k| k.stamp.id).collect::<Vec<_>>(), [second]);
    assert_eq!(cursor(&alice, c).unwrap(), r.cursor);
}

// notes/chat.md Message: a reply id is text another writer chose: one naming a commit is a reply,
// anything else is none.
#[test]
fn a_reply_names_a_commit_or_nothing() {
    let db = node(1, &clock());
    let c = create(&db, &Options::default(), db.node()).unwrap();
    let id = post(&db, c, "first");
    let reply = |r: &str| schema::Message { text: String::new(), name: None, reply_to: Some(r.into()) }.reply();
    assert_eq!(reply(&id.to_string()), Some(id));
    assert_eq!(reply("not an id"), None);
    assert_eq!(msg("x").reply(), None);
}

/// The texts of chat `c`'s messages at `db`, by arrival.
fn texts(db: &Osis, c: Tid) -> Vec<String> {
    since(db, c, None, 100).unwrap().messages.iter().map(|k| text(&k.at(c, MSG).unwrap().body)).collect()
}

// notes/dogfood.md (the shared node), spec/sync-set.md §2 The node's role, spec/links.md §2 Redeeming, spec/links.md §2
// Redeem: a node of its own account, granted sync on the chat and its link's K by `relay` and told
// of both by locators, keeps both in a blind store by holding them from its node thing; a member
// joins by the link and syncs both ways with the admin through that node alone, the two never meeting.
#[test]
fn a_member_joins_and_syncs_through_a_relay_holding_from_its_node_thing() {
    let c0 = clock();
    let net = ManualNet::new(c0.clone());
    let host = on(&net, 30, &c0);
    let host_acc = osis_account::Account::make(&host).unwrap();
    let addr = host.listen(&["peer://127.0.0.1:1".parse().unwrap()]).unwrap().remove(0);
    let contact = host_acc.realm().contact_link(&host, None).unwrap();
    let alice = dialing(&net, 10, &c0, std::slice::from_ref(&addr));
    let account = osis_account::Account::make(&alice).unwrap();
    drive(&net, account.realm().add_contact(&alice, &contact)).unwrap();
    let c = create(&alice, &Options { name: "room".into(), ..Options::default() }, account.thing()).unwrap();
    assert!(alice.holds(account.thing(), c).unwrap(), "held by its holder, so it reaches the account's other nodes");
    let link = alice.make_link(c, Role::Write, account.thing(), LinkOpts::default()).unwrap();
    let k = alice.links().unwrap().into_iter().find(|l| l.target == c).unwrap().id.thing();
    assert_eq!(relay(&alice, c, host_acc.thing()).unwrap(), [c, k]);
    net.run();
    // the host is told of both by Alice's locators, and holds each from its node thing
    let root = host.node();
    for t in [c, k] {
        drive(&net, host.redeem(&alice.locator(t).unwrap(), root)).unwrap();
    }
    net.run();
    assert!(host.engine(|e| e.closure_holds(&c) && e.closure_holds(&k)), "the relay keeps the chat and K");
    assert!(host.at(c, SETTINGS).get().unwrap().is_none(), "unread");
    let bob = dialing(&net, 20, &c0, &[addr]);
    let bob_acc = osis_account::Account::make(&bob).unwrap();
    assert_eq!(drive(&net, bob.redeem(&link, bob_acc.thing())).unwrap(), c);
    post(&bob, c, "hi from bob");
    net.run();
    assert_eq!(texts(&alice, c), ["hi from bob"]);
    post(&alice, c, "hi from alice");
    net.run();
    assert_eq!(texts(&bob, c), ["hi from bob", "hi from alice"]);
}

/// A node opened over one store again for each command, as the CLI runs one.
struct Runs<'a> {
    net: &'a ManualNet,
    c: std::sync::Arc<osis::internals::ManualClock>,
    store: osis::MemStore,
    dial: Vec<osis::Address>,
    seed: u64,
}

impl Runs<'_> {
    fn open(&mut self, new: bool) -> Osis {
        let mut o = osis::internals::Opening::at(osis::Store::Memory(self.store.clone()));
        self.seed += 1;
        o.app.internals.seed = Some(self.seed);
        o.app.internals.clock = Some(self.c.clone());
        o.app.internals.net = Some(self.net.clone());
        o.cfg.dial = self.dial.clone();
        if new { osis::internals::create(o) } else { osis::internals::open(o) }.unwrap()
    }
    fn run<R>(&mut self, f: impl FnOnce(&Osis) -> R) -> R {
        let db = self.open(false);
        let r = f(&db);
        self.net.run();
        assert_eq!(db.close().unwrap(), osis::Close::Closed);
        self.net.run();
        r
    }
}

// notes/dogfood.md: the same, every step a run of its own as the CLI makes it, the relay holding both from its
// account, and the admin away while the member joins.
#[test]
fn a_member_joins_through_a_relay_each_step_its_own_run() {
    let c0 = clock();
    let net = ManualNet::new(c0.clone());
    let host = on(&net, 30, &c0);
    let host_acc = osis_account::Account::make(&host).unwrap();
    let addr = host.listen(&["peer://127.0.0.1:1".parse().unwrap()]).unwrap().remove(0);
    let contact = host_acc.realm().contact_link(&host, None).unwrap();
    let node = |seed: u64| Runs { net: &net, c: c0.clone(), store: osis::MemStore::new(), dial: vec![addr.clone()], seed };
    let mut alice = node(100);
    let me = |db: &Osis| osis_account::Account::of(db).unwrap().unwrap();
    let first = alice.open(true);
    osis_account::Account::make(&first).unwrap();
    assert_eq!(first.close().unwrap(), osis::Close::Closed);
    alice.run(|db| drive(&net, me(db).realm().add_contact(db, &contact)).unwrap());
    let c = alice.run(|db| create(db, &Options { name: "room".into(), ..Options::default() }, me(db).thing()).unwrap());
    let link = alice.run(|db| db.make_link(c, Role::Write, me(db).thing(), LinkOpts::default()).unwrap());
    let ks = alice.run(|db| relay(db, c, host_acc.thing()).unwrap());
    let locators: Vec<osis::Link> = alice.run(|db| ks.iter().map(|t| db.locator(*t).unwrap()).collect());
    let daemon = alice.open(false);
    net.run();
    for l in &locators {
        drive(&net, host.redeem(l, host_acc.thing())).unwrap();
    }
    net.run();
    assert_eq!(host.status().unwrap().things[&c].state, osis::SyncState::Synced, "the relay shares the chat with its admin");
    let mut bob = node(200);
    let first = bob.open(true);
    osis_account::Account::make(&first).unwrap();
    assert_eq!(first.close().unwrap(), osis::Close::Closed);
    // the run that joins ends as the call returns: what it wrote goes out with the next
    let db = bob.open(false);
    assert_eq!(net.drive(db.redeem(&link, me(&db).thing())).0.unwrap(), c);
    assert_eq!(db.close().unwrap(), osis::Close::Closed);
    bob.run(|_| ());
    bob.run(|db| post(db, c, "hi from bob"));
    net.run();
    assert_eq!(texts(&daemon, c), ["hi from bob"]);
    post(&daemon, c, "hi from alice");
    net.run();
    assert_eq!({ bob.run(|_| ()); bob.run(|db| texts(db, c)) }, ["hi from bob", "hi from alice"]);
}
