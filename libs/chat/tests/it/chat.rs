use super::*;
use osis::core::RETENTION;
use osis::{Body, CommitId, Error, History, LinkOpts, PurgeBy, Role, Scope, Start, Tid};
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
        Body::Value(Some(m)) => m.text.clone(),
        b => format!("{b:?}"),
    }
}

/// Each version of message `id`, oldest first, as its text.
fn versions(db: &Osis, c: Tid, id: CommitId) -> Vec<String> {
    db.history(&Scope::Commit(id), Start::Oldest, 99).unwrap().items.iter().map(|k| text(&k.at(c, MSG).unwrap().body)).collect()
}

/// Message `id` as listed: its newest text, and whether it reads edited.
fn shown(db: &Osis, c: Tid, id: CommitId) -> (String, bool) {
    let all = db.history(&messages(c), Start::Newest, 99).unwrap().items;
    let p = all.iter().find(|k| k.id == id).unwrap().at(c, MSG).unwrap();
    let alone = message(db, c, id).unwrap().unwrap();
    assert_eq!(alone.at(c, MSG).unwrap().body, p.body, "one message reads as in its chat");
    (text(&p.body), p.edited.is_some())
}

// notes/chat.md Create, spec/history.md §9 (a write is one commit), spec/history.md §3 (The
// setting), spec/keys.md §2: a chat is one commit holding its record, its settings, its
// `retention^.0` (messages kept for good, the disappearing expiry, replacements refused when
// editing is off, the retain default) and its admin's strong; minted with that admin, its key derived from the admin's until its
// first grant gives it one of its own; this account its admin.
#[test]
fn create_is_one_whole_commit() {
    let db = node(1, &clock());
    let a = osis_account::Account::make(&db).unwrap();
    let day = std::time::Duration::from_secs(86_400);
    let n = commits(&db);
    let c = create(&db, &Options { name: "room".into(), purge_by: PurgeBy::Admin, edit: None, disappear: Some(day), retain_copies: false }, a.actor(), a.home()).unwrap();
    assert_eq!(commits(&db), n + 1, "one commit");
    let keys = |db: &Osis, c: Tid| db.engine(|e| e.commit_ids().iter().filter_map(|x| e.header(x)).any(|h| h.aspects.iter().any(|a| a.tid == c && a.ak.as_str() == "keys.0")));
    assert!(!keys(&db, c), "its key derived until shared");
    assert_eq!(db.role_on(c).unwrap(), Some(Role::Admin));
    let s = db.at(c, SETTINGS).get().unwrap().unwrap();
    assert_eq!((s.name.as_str(), s.purge), ("room", Some(Deletes::Admins)));
    let r = db.at(c, RETENTION).get().unwrap().unwrap();
    let e = &r.rules[&MSG.name()];
    assert_eq!((e.history, e.expires, e.refuse_replace, r.retain_copies), (Some(History::Forever), Some(day), true, false));
    let d = create(&db, &Options::default(), db.node_actor(), db.node_root()).unwrap();
    let r = db.at(d, RETENTION).get().unwrap().unwrap();
    let e = &r.rules[&MSG.name()];
    assert_eq!((e.expires, e.refuse_replace, r.retain_copies), (None, false, true), "the defaults");
    assert_eq!(db.at(d, SETTINGS).get().unwrap().unwrap().purge, None, "author or admin");
    let other = node(2, &clock());
    deliver(&other, &db);
    db.set_role(c, other.author(), crate::full(Role::Read), Default::default()).unwrap();
    assert!(keys(&db, c), "its first grant gives it its keys");
}

// notes/chat.md Edit, spec/validity.md §2: an edit keeps the message's id and reads its
// newest text, marked edited; by default (`EditMode::Purge`) the old text is purged in the same
// commit, under `Keep` it stays as a version; with editing off the edit is `Invalid`.
#[test]
fn edit_modes() {
    let db = node(1, &clock());
    for mode in [Some(EditMode::Purge), Some(EditMode::Keep), None] {
        let c = create(&db, &Options { edit: mode.clone(), ..Options::default() }, db.node_actor(), db.node_root()).unwrap();
        let id = post(&db, c, "first");
        if mode.is_none() {
            assert!(matches!(edit(&db, c, id, "second"), Err(Error::Invalid(_))));
            assert_eq!(shown(&db, c, id), ("first".into(), false));
            continue;
        }
        edit(&db, c, id, "second").unwrap();
        assert_eq!(shown(&db, c, id), ("second".into(), true), "{mode:?}");
        let k = message(&db, c, id).unwrap().unwrap();
        let m = match k.at(c, MSG).unwrap().body {
            Body::Value(Some(m)) => m,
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
        let c = create(&alice, &Options { purge_by, ..Options::default() }, alice.node_actor(), alice.node_root()).unwrap();
        alice.set_role(c, bob.author(), crate::full(Role::Write), Default::default()).unwrap();
        // alice hands bob the channel's locator, which he redeems (a grant tells nobody)
        let link = alice.engine(|e| e.locator(&c, Vec::new())).unwrap();
        let held_from = bob.node_root();
        bob.engine(|e| e.follow_locator(&link, held_from)).unwrap();
        { let mut w = bob.write(); w.at(bob.node_root(), osis::core::HOLDS).add(&osis::Strong(c)).unwrap(); w.commit().unwrap(); }
        let hers = post(&alice, c, "hers");
        deliver(&alice, &bob);
        // what came while the channel's key was still derived, which bob could not open, again now he holds
        // it (sync pulls a thing anew as it enters)
        deliver(&alice, &bob);
        let r = edit(&bob, c, hers, "forged");
        assert!(matches!(r, Err(Error::Invalid(_))), "another's message: {r:?}");
        let his = post(&bob, c, "first");
        edit(&bob, c, his, "second").unwrap();
        assert_eq!(shown(&bob, c, his), ("second".into(), true));
        let v = versions(&bob, c, his);
        assert_eq!(v[0].starts_with("Purged"), gone, "{purge_by:?}: {v:?}");
    }
}

// notes/chat.md Read: what was not shown yet comes, the oldest first, whenever it came: a post made offline, stamped before
// what was shown, too; an edit comes as its message again, with its new text, a deletion not; what was shown comes no more;
// `n` bounds a read and `more` says there is more.
#[test]
fn unseen_is_what_was_not_shown() {
    let c0 = clock();
    let (alice, bob) = (node(1, &c0), node(2, &c0));
    deliver(&bob, &alice);
    let c = create(&alice, &Options::default(), alice.node_actor(), alice.node_root()).unwrap();
    alice.set_role(c, bob.author(), crate::full(Role::Write), Default::default()).unwrap();
    // bob holds the chat: he writes only what he holds (spec/sync-set.md §2 Writing)
    let mut w = bob.write();
    w.at(bob.node_root(), osis::core::HOLDS).add(&osis::Strong(c)).unwrap();
    w.commit().unwrap();
    // its record arriving ends a pass of its unit at once, bob having no peer (spec/sync-status.md
    // §1), before its grant: its settings, dropped then, come with the next delivery
    deliver(&alice, &bob);
    deliver(&alice, &bob);
    c0.advance(10);
    let late = post(&bob, c, "made offline");
    c0.advance(10);
    let first = post(&alice, c, "first");
    // what `n` are new, then shown
    let show = |n: usize| {
        let p = unseen(&alice, c, n).unwrap();
        seen(&alice, c, &p.items).unwrap();
        (p.items.iter().map(|k| (k.id, text(&k.at(c, MSG).unwrap().body))).collect::<Vec<_>>(), p.more)
    };
    assert_eq!(show(10), (vec![(first, "first".into())], false));
    assert_eq!(show(10), (vec![], false), "nothing new");
    c0.advance(10);
    deliver(&bob, &alice);
    assert_eq!(show(10), (vec![(late, "made offline".into())], false), "late, and not shown yet");
    c0.advance(10);
    edit(&alice, c, first, "edited").unwrap();
    let second = post(&alice, c, "second");
    assert_eq!(show(1), (vec![(first, "edited".into())], true), "an edit is its message again");
    assert_eq!(show(10), (vec![(second, "second".into())], false));
    let mut w = alice.write();
    w.at(c, MSG).purge(osis::Purge::Commit(second)).unwrap();
    w.commit().unwrap();
    assert_eq!(show(10), (vec![], false), "a deletion is no new message");
    // it is this node's: another chat has its own
    let d = create(&alice, &Options::default(), alice.node_actor(), alice.node_root()).unwrap();
    post(&alice, d, "elsewhere");
    assert_eq!(unseen(&alice, d, 9).unwrap().items.len(), 1);
}

// notes/chat.md Read: what is remembered is bounded: the newest messages shown stay known, and nothing older comes as new.
#[test]
fn what_was_shown_is_remembered_within_bounds() {
    let c0 = clock();
    let db = node(1, &c0);
    let c = create(&db, &Options::default(), db.node_actor(), db.node_root()).unwrap();
    let mut shown = 0;
    for _ in 0..3 {
        for n in 0..250 {
            post(&db, c, &n.to_string());
        }
        loop {
            let p = unseen(&db, c, 100).unwrap();
            seen(&db, c, &p.items).unwrap();
            shown += p.items.len();
            if !p.more {
                break;
            }
        }
    }
    assert_eq!(shown, 750, "each once");
    let held = db.at(db.node_root(), schema::SEEN).get().unwrap().unwrap();
    assert!(held[&osis::Weak(c)].len() < 750);
}

// notes/chat.md Message: a reply id is text another writer chose: one naming a commit is a reply,
// anything else is none.
#[test]
fn a_reply_names_a_commit_or_nothing() {
    let db = node(1, &clock());
    let c = create(&db, &Options::default(), db.node_actor(), db.node_root()).unwrap();
    let id = post(&db, c, "first");
    let reply = |r: &str| schema::Message { text: String::new(), name: None, reply_to: Some(r.into()) }.reply();
    assert_eq!(reply(&id.to_string()), Some(id));
    assert_eq!(reply("not an id"), None);
    assert_eq!(msg("x").reply(), None);
}

/// The texts of chat `c`'s messages at `db`, oldest first.
fn texts(db: &Osis, c: Tid) -> Vec<String> {
    db.history(&messages(c), Start::Oldest, 100).unwrap().items.iter().map(|k| text(&k.at(c, MSG).unwrap().body)).collect()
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

// notes/dogfood.md (the shared node), spec/links.md §2 Redeeming: a node of its own account, granted sync on the chat and
// told of it by a locator, keeps it in a blind store; a member joins by the link and syncs both ways with the admin through that node
// alone. Every step is a run of its own as the CLI makes it, and the admin is away while the member joins.
#[test]
fn a_member_joins_through_a_blind_store_each_step_its_own_run() {
    let c0 = clock();
    let net = ManualNet::new(c0.clone());
    let shared = on(&net, 30, &c0);
    let shared_acc = osis_account::Account::make(&shared).unwrap();
    let addr = shared.listen(&["peer://127.0.0.1:1".parse().unwrap()]).unwrap().remove(0);
    let contact = shared_acc.realm().contact_link(&shared, None).unwrap();
    let node = |seed: u64| Runs { net: &net, c: c0.clone(), store: osis::MemStore::new(), dial: vec![addr.clone()], seed };
    let mut alice = node(100);
    let me = |db: &Osis| osis_account::Account::of(db).unwrap().unwrap();
    let first = alice.open(true);
    osis_account::Account::make(&first).unwrap();
    assert_eq!(first.close().unwrap(), osis::Close::Closed);
    alice.run(|db| drive(&net, me(db).realm().add_contact(db, &contact)).unwrap());
    let c = alice.run(|db| create(db, &Options { name: "room".into(), ..Options::default() }, me(db).actor(), me(db).home()).unwrap());
    alice.run(|db| db.set_role(c, shared_acc.actor(), crate::full(Role::Sync), Default::default()).unwrap());
    let link = alice.run(|db| db.make_link(c, Role::Write, me(db).home(), LinkOpts::default()).unwrap());
    let locator = alice.run(|db| db.locator(c).unwrap());
    let daemon = alice.open(false);
    net.run();
    drive(&net, shared.redeem(&locator, shared_acc.home())).unwrap();
    net.run();
    assert_eq!(shared.status(c).unwrap().state, osis::SyncState::Synced, "the shared node has the chat of its admin");
    assert!(shared.at(c, SETTINGS).get().unwrap().is_none(), "unread");
    let mut bob = node(200);
    let first = bob.open(true);
    osis_account::Account::make(&first).unwrap();
    assert_eq!(first.close().unwrap(), osis::Close::Closed);
    // the run that joins ends as the call returns: what it wrote goes out with the next
    let db = bob.open(false);
    assert_eq!(net.drive(db.redeem(&link, me(&db).home())).0.unwrap(), c);
    assert_eq!(db.close().unwrap(), osis::Close::Closed);
    bob.run(|_| ());
    bob.run(|db| post(db, c, "hi from bob"));
    net.run();
    assert_eq!(texts(&daemon, c), ["hi from bob"]);
    post(&daemon, c, "hi from alice");
    net.run();
    assert_eq!({ bob.run(|_| ()); bob.run(|db| texts(db, c)) }, ["hi from bob", "hi from alice"]);
}
