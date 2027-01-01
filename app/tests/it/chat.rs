//! Chats across two accounts (commits delivered by hand, as in `share`): list, open, send, receive,
//! replies and the sender's name. Redeeming a new chat's link needs a peer: checked by hand; a link
//! to something already held does not.
use osis::internals::Internals as _;
use osis::{CommitId, LinkOpts, Osis, Role, Tid};
use osis::internals::ManualClock;
use osis_app::facets::log as chat;
use std::sync::Arc;
use crate::common::{clock, node, sync};

/// Sets the profile's name.
fn set_name(db: &Osis, name: &str) -> osis::Result<()> {
    let p = osis_account::Account::of(db)?.and_then(|a| a.realm().profile(db).transpose()).transpose()?.ok_or(osis::Error::Invalid("no profile".into()))?;
    let mut w = db.write();
    w.at(p, osis::core::NAME).set(&name.to_string())?;
    w.commit()?;
    Ok(())
}

/// What the app sends, over a node with no window.
fn send(db: &Osis, c: Tid, subject: &str, text: &str, reply_to: Option<CommitId>) -> osis::Result<CommitId> {
    chat::send(&osis_kit::store::Data::new(db.clone(), osis_kit::store::Registry::kit()), c, subject, text, reply_to)
}

fn fire(db: &Osis, c: osis::Tid, m: osis_chat::schema::Message) {
    let mut w = db.write();
    w.at(c, osis_chat::schema::MSG).fire(&m).unwrap();
    w.commit().unwrap();
}

/// Two accounts and a chat `a` made with `opts` that `b` may write in and holds.
fn shared(opts: &osis_chat::Options) -> (Arc<ManualClock>, Osis, Osis, Tid) {
    let clock = clock();
    let (a, b) = (node(1, &clock), node(2, &clock));
    sync(&a, &b);
    let c = osis_chat::create(&a, opts, crate::common::account(&a).unwrap(), crate::common::home(&a).unwrap()).unwrap();
    a.set_role(c, crate::common::account(&b).unwrap(), crate::common::full(Role::Write), Default::default()).unwrap();
    // `a` tells `b` (its locator of the chat), which `b` follows and holds the chat by
    let link = a.engine(|e| e.locator(&c, Vec::new())).unwrap();
    let held_from = crate::common::home(&b).unwrap();
    b.engine(|e| e.follow_locator(&link, held_from)).unwrap();
    { let mut w = b.write(); w.at(b.node_root(), osis::core::HOLDS).add(&osis::Strong(c)).unwrap(); w.commit().unwrap(); }
    (clock, a, b, c)
}

#[test]
fn two_people_chat() {
    let (clock, a, b, c) = shared(&osis_chat::Options { name: "channel".into(), ..Default::default() });
    set_name(&a, "Alice").unwrap();
    assert_eq!(chat::my_name(&a).unwrap().as_deref(), Some("Alice"));
    let first = send(&a, c, "Hello", "first post", None).unwrap();
    clock.advance(1000);
    sync(&a, &b);

    // Bob holds it now: listed, readable
    assert_eq!(chat::name(&b, c).unwrap(), "channel");
    let got = chat::recent(&b, c, 20).unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!((got[0].who.as_str(), got[0].text.as_str(), got[0].mine), ("Alice", "Hello\n\nfirst post", false));

    // Bob answers without a subject; the reply names Alice's message
    set_name(&b, "Bob").unwrap();
    send(&b, c, "", "hi back", Some(first)).unwrap();
    assert!(send(&b, c, " ", "  ", None).is_err());
    clock.advance(1000);
    sync(&a, &b);
    let got = chat::recent(&a, c, 20).unwrap();
    assert_eq!(got.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), vec!["Hello\n\nfirst post", "hi back"]);
    assert_eq!(got[1].who, "Bob");
    assert_eq!(got[1].reply_to, Some((first, "Alice: Hello".to_string())));
    assert!(got[0].mine && !got[1].mine);
    // the newest n only, still oldest first
    assert_eq!(chat::recent(&a, c, 1).unwrap().iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), vec!["hi back"]);
}

/// What the CLI can do to a timeline the window shows: an edit (the newest text, marked, its
/// replies quoting it), a delete, a sender with no name or a blank one.
#[test]
fn edited_deleted_and_nameless() {
    let (clock, a, b, c) = shared(&osis_chat::Options::default());
    assert_eq!(chat::name(&a, c).unwrap(), "Chat");
    set_name(&a, "Alice").unwrap();
    let first = send(&a, c, "", "typo", None).unwrap();
    let doomed = send(&a, c, "", "oops", None).unwrap();
    clock.advance(1000);
    sync(&a, &b);
    fire(&b, c, osis_chat::schema::Message { text: "anon".into(), name: None, reply_to: None });
    fire(&b, c, osis_chat::schema::Message { text: "blank".into(), name: Some("  ".into()), reply_to: Some(first.to_string()) });
    clock.advance(1000);
    osis_chat::edit(&a, c, first, "fixed").unwrap();
    let mut w = a.write();
    w.at(c, osis_chat::schema::MSG).purge(osis::Purge::Commit(doomed)).unwrap();
    w.commit().unwrap();
    clock.advance(1000);
    sync(&a, &b);

    let got = chat::recent(&b, c, 20).unwrap();
    let shown: Vec<(&str, &str, bool)> = got.iter().map(|l| (l.who.as_str(), l.text.as_str(), l.edited)).collect();
    let short = |o: &Osis| -> String { crate::common::account(o).unwrap().to_string().chars().take(8).collect() };
    let (alice, bob) = (short(&a), short(&b));
    // a deleted body takes its name along
    assert_eq!(shown, vec![("Alice", "fixed", true), (alice.as_str(), "<deleted>", false), (bob.as_str(), "anon", false), (bob.as_str(), "blank", false)]);
    assert_eq!(got[0].id, first);
    assert_eq!(got[3].reply_to, Some((first, "Alice: fixed".to_string())));
}

/// Reading the name writes nothing; a sender with no name on its profile sends nameless, and its
/// profile's name once it has one.
#[test]
fn reading_the_name_writes_nothing() {
    let a = node(0, &clock());
    let c = osis_chat::create(&a, &osis_chat::Options::default(), crate::common::account(&a).unwrap(), crate::common::home(&a).unwrap()).unwrap();
    let before = a.engine(|e| e.commit_ids().len());
    chat::my_name(&a).unwrap();
    assert_eq!(a.engine(|e| e.commit_ids().len()), before);
    send(&a, c, "", "hi", None).unwrap();
    assert_eq!(chat::recent(&a, c, 20).unwrap()[0].text, "hi");
    set_name(&a, "Alice").unwrap();
    assert_eq!(chat::my_name(&a).unwrap().as_deref(), Some("Alice"));
}

/// A link to a chat already here (pasted by its sharer or a participant) opens it without the link's
/// peer; text that is no link still fails.
#[test]
fn join_held_chat_opens_it() {
    let (clock, a, b, c) = shared(&osis_chat::Options::default());
    let link = a.make_link(c, Role::Write, crate::common::home(&a).unwrap(), LinkOpts { until: None, single_use: false }).unwrap().to_string();
    sync(&a, &b);
    for db in [a, b] {
        // the peer never answers: a held thing opens at once
        let (tx, rx) = std::sync::mpsc::channel();
        let l = link.clone();
        std::thread::spawn(move || {
            let home = crate::common::home(&db).unwrap();
            tx.send(osis_kit::store::redeem(&db, home, &format!(" {l}\n")).map_err(|e| e.to_string()))
        });
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(20)).expect("redeem returns at once"), Ok(c));
    }
    let a = node(3, &clock);
    assert!(osis_kit::store::redeem(&a, crate::common::home(&a).unwrap(), "osis://nonsense").unwrap_err().to_string().contains("not a link"));
}

/// A quote costs one commit read, however far back the quoted message is and however often it
/// was edited: showing the newest messages, each answering the first, reads the same at N and 10N
/// messages. The quotes show the newest text.
#[test]
fn quotes_read_flat_in_history() {
    use osis::internals::costs;
    const QUOTES: usize = 20;
    let reads = |n: usize| -> (Vec<(&'static str, u64)>, Vec<chat::Line>) {
        let clock = clock();
        let a = node(0, &clock);
        let c = osis_chat::create(&a, &osis_chat::Options::default(), crate::common::account(&a).unwrap(), crate::common::home(&a).unwrap()).unwrap();
        let first = send(&a, c, "", "typo", None).unwrap();
        for i in 0..n {
            clock.advance(1);
            if i % 10 == 0 {
                osis_chat::edit(&a, c, first, &format!("fixed {i}")).unwrap();
            }
            send(&a, c, "", &format!("m{i}"), Some(first)).unwrap();
        }
        osis_chat::edit(&a, c, first, "fixed").unwrap();
        costs::take();
        let lines = chat::recent(&a, c, QUOTES).unwrap();
        let read = ["listing: place walked", "listing: commit read", "listing: body read"];
        let n: Vec<_> = costs::take().into_iter().filter(|(k, _, _)| read.contains(k)).map(|x| (x.0, x.2)).collect();
        (n, lines)
    };
    let (small, lines) = reads(30);
    let (big, _) = reads(300);
    assert!(lines.iter().all(|l| l.reply_to.as_ref().is_some_and(|(_, q)| q.ends_with(": fixed"))), "{lines:?}");
    assert_eq!(small, big, "listing work for {QUOTES} quotes of the first message, 30 against 300 messages back");
}

