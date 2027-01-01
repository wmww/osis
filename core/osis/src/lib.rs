//! osis stores an app's data on the user's own machines and keeps it in sync between them and with
//! whoever it is shared with, directly, with no server required. Apps read and write
//! plain values locally, online or not, and are told when anything changes.
//!
//! The data is made of **things**. A thing has an identity (a `Tid`) and any number of **aspects**,
//! each one typed value under a name like `note:title.0`, so many apps can share one thing and each
//! read the parts it understands. A thing references others in its values.
//! A running osis with its own store is a **node**, and `Osis` is a handle to one. A node holds what its **node root**
//! (`node_root()`), a thing of its own, reaches by strong references.
//!
//! Who may do what on a thing is said by its **grants**, each a role given to an **actor** (an `ActorId`). An actor is
//! no thing: nothing is written on it. It is whoever acts, seen by the same ID everywhere. A node is one
//! (`actor()`), and so is a link. A thing can be given one (`make_actor`): whoever has a role on the thing then acts
//! as that actor wherever it is granted something. So a team is a thing whose grants are its members, and its actor
//! is what others see and share with. A person with several nodes is the same: an account, which a library makes
//! (osis-account).
//!
//! # A whole program
//! A shopping list two people share, with a picture of each item. One of them edits it offline, one act is undone, and in the end
//! one is put out. The sections after this one take its parts one by one. Its schema, from which a build script makes
//! `Item` and `ITEMS` (see Keys):
//! ```text
//! revision 1;
//! type item = struct { text 0: string, done 1: bool, picture 2: option<blob> };
//! aspect shop:items.0: list<item>;
//! ```
//! ```
//! use osis::core::{HOLDS, NAME, RETENTION, RetentionEntry, RetentionSetting};
//! use osis::{History, LinkOpts, Net, Osis, Reads, Result, Role, RoleOpts, Strong};
//! use std::time::Duration;
//! # use osis::internals::shop;
//! use shop::{ITEMS, Item};
//!
//! /// Waits until `done` reads true at `db`.
//! fn until(db: &Osis, done: impl Fn(&Reads) -> Result<bool> + Send + 'static) {
//!     let (tx, rx) = std::sync::mpsc::channel();
//!     let _watch = db.watch(move |w| if w.read(&done) == Ok(true) { let _ = tx.send(()); });
//!     rx.recv_timeout(Duration::from_secs(60)).expect("it did not happen");
//! }
//!
//! # let dir = std::env::temp_dir().join(format!("osis-doc-{}", std::process::id()));
//! # let _ = std::fs::remove_dir_all(&dir);
//! // On two computers of one network `lan: true` would do. Here Bob is told where Alice is.
//! let alice = Osis::in_memory(Some(Net { listen: vec!["quic://127.0.0.1:0".into()], dial: vec![], lan: false }))?;
//! let to_alice = Net { listen: vec![], dial: alice.addresses()?, lan: false };
//! let bob = Osis::create(&dir, Some(to_alice.clone()))?;
//! let bobs_actor = bob.actor();
//!
//! // Alice makes the list, which keeps its history for a day, so that what is done to it can be undone.
//! let mut w = alice.write();
//! let list = w.create(alice.actor(), None)?;
//! w.at(alice.node_root(), HOLDS).add(&Strong(list))?;
//! w.at(list, NAME).set(&"Groceries".into())?;
//! let day = RetentionEntry { history: Some(History::AfterReplaced(Duration::from_secs(86_400))), ..Default::default() };
//! w.at(list, RETENTION).set(&RetentionSetting { default: Some(day), ..Default::default() })?;
//! w.at(list, ITEMS).set(&vec![Item { text: "Milk".into(), done: false, picture: Some(vec![0; 100_000]) }])?;
//! w.commit()?;
//!
//! // Bob joins by a link, which Alice sends him.
//! let link = alice.make_link(list, Role::Write, alice.node_root(), LinkOpts::default())?;
//! # let runtime = tokio::runtime::Runtime::new().unwrap();
//! runtime.block_on(bob.redeem(&link, bob.node_root()))?;
//! until(&bob, move |r| Ok(r.at(list, ITEMS).get()?.is_some()));
//!
//! // He goes offline, ticks the milk off and adds something.
//! bob.close();
//! let bob = Osis::open(&dir, None)?;
//! let shown = bob.at(list, ITEMS).get()?.unwrap();
//! let mut new = shown.clone();
//! new[0].done = true;
//! new.push(Item { text: "Bread".into(), done: false, picture: None });
//! let mut w = bob.write();
//! w.at(list, ITEMS).edit(&shown, &new)?;
//! w.commit()?;
//! bob.close();
//!
//! // Alice meanwhile wants another milk. When Bob is back both have both.
//! let shown = alice.at(list, ITEMS).get()?.unwrap();
//! let mut new = shown.clone();
//! new[0].text = "Oat milk".into();
//! let mut w = alice.write();
//! w.at(list, ITEMS).edit(&shown, &new)?;
//! let last = w.commit()?.unwrap();
//! let bob = Osis::open(&dir, Some(to_alice))?;
//! for db in [&alice, &bob] {
//!     until(db, move |r| {
//!         let items = r.at(list, ITEMS).get()?.unwrap_or_default();
//!         Ok(items.len() == 2 && items[0].text == "Oat milk" && items[0].done)
//!     });
//! }
//!
//! // Alice takes her last act back, and nothing of Bob's.
//! let mut w = alice.write();
//! w.revert(last)?;
//! w.commit()?;
//! let items = alice.at(list, ITEMS).get()?.unwrap();
//! assert_eq!((items.len(), items[0].text.as_str(), items[0].done), (2, "Milk", true));
//!
//! // She puts him out: he reads the list no more, and the link he came by is ended with it.
//! alice.set_role(list, bobs_actor, None, RoleOpts::default())?;
//! until(&bob, move |r| Ok(r.role(list)?.is_none() && r.at(list, ITEMS).get()?.is_none()));
//! assert!(alice.links()?.is_empty());
//! # bob.close();
//! # let _ = std::fs::remove_dir_all(&dir);
//! # Ok::<(), osis::Error>(())
//! ```
//!
//! # A first write
//! A thing is minted with an admin, an actor this node acts as: here its own. A thing is minted only where something holds
//! it, by a strong reference from a thing this node holds, written in the same write: here the node root.
//! ```
//! use osis::{Osis, Strong, core};
//! let db = Osis::in_memory(None)?;
//! let mut w = db.write();
//! let list = w.create(db.actor(), None)?;
//! w.at(db.node_root(), core::HOLDS).add(&Strong(list))?;
//! w.at(list, core::NAME).set(&"Groceries".into())?;
//! w.commit()?;
//! assert_eq!(db.at(list, core::NAME).get()?.as_deref(), Some("Groceries"));
//! # Ok::<(), osis::Error>(())
//! ```
//!
//! # Keys
//! An aspect is named by a key, which also says what type its values are: an `Aspect<T>`, or for a signal a `Signal<T>`.
//! `core` has those every app shares. Your own you declare in a `.osis` file:
//! ```text
//! // note.osis
//! revision 1;
//! aspect note:title.0: string;
//! aspect note:labels.0: map<string, string>;
//! signal note:said~0: string;
//! ```
//! and a build script makes Rust of it with the crate `osis-schema`, a constant for each:
//! ```ignore
//! // build.rs
//! let made = osis_schema::generate_file("note.osis".as_ref()).unwrap();
//! std::fs::write(format!("{}/note.rs", std::env::var("OUT_DIR").unwrap()), made.code).unwrap();
//! // lib.rs
//! mod note {
//!     use osis::generated as osis_schema;
//!     include!(concat!(env!("OUT_DIR"), "/note.rs"));
//! }
//! ```
//!
//! What a value may be:
//!
//! - `string`, `text` (merged letter by letter where two edit it at once), `blob` (bytes), `bool`, `int`, `float`;
//! - `timestamp` and `duration` (milliseconds), `date` (a day, in no zone), `localtime`;
//! - `strong` and `weak`, a reference to a thing, or `ref`, either;
//! - `list<T>`, `set<T>`, `map<K, V>`, `option<T>`;
//! - `struct { text 0: string, done 1: bool }` and `enum { open 0, closed 1 (string) }`, whose numbers are what is stored, so a name
//!   may change and a number never. `type item = struct { ... };` gives one a name to use elsewhere, and a struct in Rust;
//! - `counter<int>`, where what several add at once adds up, `max<int>` and `min<int>`.
//!
//! The marks in an aspect's name say how it is kept: `chat:typing+.0` is ephemeral, `chat:rules^.0` for the thing's admins alone to
//! write, and `chat:msg~0` a signal, each declared with the word for it before `aspect` or `signal` (`ephemeral`, `admin`). The
//! number at the end is its version: to change what is stored in a way the old app cannot read, declare the next one beside it.
//!
//! Below, `note` is this module. An aspect that is not there reads as `None`.
//! ```
//! # use osis::Osis;
//! # use osis::internals::note;
//! # let db = Osis::in_memory(None)?;
//! # let mut w = db.write();
//! # let t = w.create(db.actor(), None)?;
//! # w.at(db.node_root(), osis::core::HOLDS).add(&osis::Strong(t))?;
//! # w.commit()?;
//! let mut w = db.write();
//! w.at(t, note::TITLE).set(&"Groceries".into())?;
//! w.commit()?;
//! assert_eq!(db.at(t, note::TITLE).get()?.as_deref(), Some("Groceries"));
//! assert_eq!(db.at(t, note::LABELS).get()?, None);
//! # Ok::<(), osis::Error>(())
//! ```
//!
//! What handles aspects it was not compiled for, such as a form, reads the schema at run time. Its values are `Value`s, and a
//! key says what they look like.
//! ```
//! # use osis::{Ak, AnyKey, Schema, Shape};
//! let schema = Schema::parse("t.osis", "revision 1; aspect t:done.0: bool;")?;
//! let key = schema.key(&Ak::new("t:done.0").unwrap()).unwrap();
//! assert_eq!(key.value_type().map(|t| t.shape()), Some(Shape::Bool));
//! let AnyKey::Aspect(done) = key else { panic!("a signal is another case") };
//! // `done` is an `Aspect<Value>`, and goes where any does
//! # Ok::<(), osis::Error>(())
//! ```
//!
//! # Paths
//! `path` goes to a position inside a value, to read or write it alone: only that is loaded.
//! ```
//! # use osis::{Osis, p};
//! # use osis::internals::note;
//! # let db = Osis::in_memory(None)?;
//! # let mut w = db.write();
//! # let t = w.create(db.actor(), None)?;
//! # w.at(db.node_root(), osis::core::HOLDS).add(&osis::Strong(t))?;
//! # w.commit()?;
//! let mut w = db.write();
//! w.at(t, note::LABELS).path(p!["color"]).set(&"red".to_string())?;
//! w.commit()?;
//! let color: Option<String> = db.at(t, note::LABELS).path(p!["color"]).get()?;
//! assert_eq!(color.as_deref(), Some("red"));
//! # Ok::<(), osis::Error>(())
//! ```
//!
//! # Set and edit
//! Others may be writing the same value. `edit(base, new)` writes only what the user changed since
//! `base`, so their change to another field survives: use it, or path writes, for anything a user
//! edits. `set` makes the value equal to what you pass: fields you did not touch are written back,
//! and an equal value writes nothing. Where each write counts, such as a message in a log, fire a signal.
//! ```
//! # use osis::Osis;
//! # use osis::internals::note;
//! # use std::collections::BTreeMap;
//! # let db = Osis::in_memory(None)?;
//! # let mut w = db.write();
//! # let t = w.create(db.actor(), None)?;
//! # w.at(db.node_root(), osis::core::HOLDS).add(&osis::Strong(t))?;
//! # w.commit()?;
//! let shown = BTreeMap::from([("color".to_string(), "red".to_string()), ("size".to_string(), "s".to_string())]);
//! let mut w = db.write();
//! w.at(t, note::LABELS).set(&shown)?;
//! w.commit()?;
//! // the user picks another size
//! let mut edited = shown.clone();
//! edited.insert("size".into(), "m".into());
//! let mut w = db.write();
//! w.at(t, note::LABELS).edit(&shown, &edited)?;
//! w.commit()?;
//! assert_eq!(db.at(t, note::LABELS).get()?, Some(edited));
//! # Ok::<(), osis::Error>(())
//! ```
//!
//! # One write, one commit
//! A `Write` is one commit, whole at every node, or it fails `Invalid` before anything applies, saying
//! what cannot share a commit. Writing several commits is up to you. Keys marked `+` are
//! **ephemeral**: shared with other nodes, held in memory, never stored.
//! ```
//! # use osis::{Osis, Error, Time};
//! # use osis::internals::note;
//! # let db = Osis::in_memory(None)?;
//! # let mut w = db.write();
//! # let t = w.create(db.actor(), None)?;
//! # w.at(db.node_root(), osis::core::HOLDS).add(&osis::Strong(t))?;
//! # w.commit()?;
//! // memory and disk are two commits: a peer could see one without the other
//! let mut w = db.write();
//! w.at(t, note::TITLE).set(&"edited".into())?;
//! w.at(t, note::TYPING).set(&true)?;
//! assert!(matches!(w.commit(), Err(Error::Invalid(_))));
//! // each aspect's write may have an end of its own
//! let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
//! let soon = Some(Time(now.as_millis() as u64 + 5_000));
//! let mut w = db.write();
//! w.at(t, note::TITLE).ends(soon).set(&"for now".into())?;
//! w.at(t, note::TEXT).set(&"stays".into())?;
//! w.commit()?;
//! // a thing with an end goes whole at every node, with everything on it
//! let mut w = db.write();
//! let brief = w.create(db.actor(), soon)?;
//! w.at(db.node_root(), osis::core::HOLDS).add(&osis::Strong(brief))?;
//! w.at(brief, note::TITLE).set(&"gone soon".into())?;
//! w.commit()?;
//! # Ok::<(), osis::Error>(())
//! ```
//!
//! # Watching
//! `watch` calls you soon, and again each time something you read through it would read otherwise, wherever the change came
//! from: a write here or at another node, a role given or lost, something that expired. What a `read` is given has every read
//! there is, so everything can be watched, and all that one `read` reads is of one moment. Nothing else waits: to wait for
//! something is to watch it.
//! ```
//! # use osis::Osis;
//! # use osis::internals::note;
//! # let db = Osis::in_memory(None)?;
//! # let mut w = db.write();
//! # let t = w.create(db.actor(), None)?;
//! # w.at(db.node_root(), osis::core::HOLDS).add(&osis::Strong(t))?;
//! # w.commit()?;
//! let (tx, rx) = std::sync::mpsc::channel();
//! let watch = db.watch(move |w| {
//!     let _ = tx.send(w.read(|r| r.at(t, note::TITLE).get()));
//! });
//! assert_eq!(rx.recv().unwrap(), Ok(None));
//! let mut w = db.write();
//! w.at(t, note::TITLE).set(&"Groceries".into())?;
//! w.commit()?;
//! assert_eq!(rx.recv().unwrap(), Ok(Some("Groceries".into())));
//! drop(watch); // and no call comes after
//! # Ok::<(), osis::Error>(())
//! ```
//!
//! Calls come one at a time, on a thread of osis's own. One may write, and do anything else. Several changes may come as one
//! call. Reading at a position inside a value (`path`) listens there alone: a write elsewhere in the aspect calls nothing.
//!
//! To read a lot as of one moment, and not listen, read by a watch that does nothing: `db.watch(|_| ()).read(|r| ...)`.
//!
//! To draw on a thread of your own, have the call wake that thread, and `read` through the watch there. From async code, send
//! what was read to a channel of whichever runtime you use and await that.
//! ```
//! # use osis::{Osis, p};
//! # use osis::internals::note;
//! # let db = Osis::in_memory(None)?;
//! # let mut w = db.write();
//! # let t = w.create(db.actor(), None)?;
//! # w.at(db.node_root(), osis::core::HOLDS).add(&osis::Strong(t))?;
//! # w.commit()?;
//! let (wake, woken) = std::sync::mpsc::channel();
//! let watch = db.watch(move |_| { let _ = wake.send(()); });
//! woken.recv().unwrap();
//! let size = || watch.read(|r| r.at(t, note::LABELS).path::<String>(p!["size"]).get());
//! assert_eq!(size()?, None);
//! let mut w = db.write();
//! w.at(t, note::LABELS).path(p!["color"]).set(&"red".to_string())?; // no call
//! w.at(t, note::LABELS).path(p!["size"]).set(&"m".to_string())?;
//! w.commit()?;
//! woken.recv().unwrap();
//! assert_eq!(size()?.as_deref(), Some("m"));
//! # Ok::<(), osis::Error>(())
//! ```
//!
//! # Backlinks
//! A value names a thing only by a reference, and the writer always says which kind: a `Strong`
//! says the target belongs with the thing holding it, a `Weak` only points. `Tid` converts into
//! either with `.into()`.
//! `backlinks` pages through the references to a thing in current values, each with its thing and its aspect.
//! ```
//! # use osis::{Osis, Weak};
//! # use osis::internals::note;
//! # let db = Osis::in_memory(None)?;
//! # let mut w = db.write();
//! # let t = w.create(db.actor(), None)?;
//! # w.at(db.node_root(), osis::core::HOLDS).add(&osis::Strong(t))?;
//! # w.commit()?;
//! let mut w = db.write();
//! let other = w.create(db.actor(), None)?;
//! w.at(db.node_root(), osis::core::HOLDS).add(&osis::Strong(other))?;
//! w.at(t, note::ABOUT).set(&Weak(other))?;
//! w.commit()?;
//! let page = db.backlinks(other, None, None)?;
//! let found: Vec<_> = page.items.iter().map(|l| (l.thing, l.aspect.as_str(), l.strong)).collect();
//! assert!(found.contains(&(t, "note:about.0", false)));
//! assert!(found.contains(&(db.node_root(), "holds.0", true)), "what holds it");
//! # Ok::<(), osis::Error>(())
//! ```
//!
//! # History and reverting
//! `history` shows the commits on a thing or on aspects of it, anyone's, each with what it wrote there: as far back as the
//! thing keeps them (its setting `core::RETENTION`, which its admins write; without one, nothing). A commit that is in
//! history can be taken back (`Write::revert`), and a revert is a commit like any other, so it can be taken back too.
//! What a user's Undo takes back is for the app to say: `commit` gives the ID to remember.
//! ```
//! # use osis::{Osis, History, Scope, Start};
//! # use osis::internals::note;
//! # use osis::core::{RETENTION, RetentionEntry, RetentionSetting};
//! # use std::time::Duration;
//! # let db = Osis::in_memory(None)?;
//! # let mut w = db.write();
//! # let t = w.create(db.actor(), None)?;
//! # w.at(db.node_root(), osis::core::HOLDS).add(&osis::Strong(t))?;
//! # w.commit()?;
//! // what is replaced stays a day, so a revert can write it back
//! let day = History::AfterReplaced(Duration::from_secs(86_400));
//! let entry = RetentionEntry { history: Some(day), ..Default::default() };
//! let mut w = db.write();
//! w.at(t, RETENTION).set(&RetentionSetting { default: Some(entry), ..Default::default() })?;
//! w.at(t, note::TITLE).set(&"Groceries".into())?;
//! w.commit()?;
//! let mut w = db.write();
//! w.at(t, note::TITLE).set(&"Shopping".into())?;
//! let change = w.commit()?.unwrap();
//! let mut w = db.write();
//! w.revert(change)?;
//! let undo = w.commit()?.unwrap();
//! assert_eq!(db.at(t, note::TITLE).get()?.as_deref(), Some("Groceries"));
//! let newest = db.history(&Scope::Thing(t), Start::Newest, 10)?.items.remove(0);
//! assert_eq!((newest.id, newest.reverts), (undo, Some(change)));
//! # Ok::<(), osis::Error>(())
//! ```
//!
//! # Sync
//! Everything works with nobody online; sync catches up whenever two nodes meet. A node syncs what
//! its node root holds with every node it reaches that holds it too; `status` says how that stands.
//!
//! A node is on a network only where it is opened with a `Net`. On one local network nodes find each other by themselves
//! (`Net::lan`). Elsewhere one has to listen where others reach it (`Net::listen`) and be dialed by them (`Net::dial`): mostly a
//! server they all dial, which is given `sync` on what they share and can read none of it, so that two of them need not be
//! online at once.
//! ```
//! # use osis::Osis;
//! let db = Osis::in_memory(None)?;
//! assert!(!db.status(db.node_root())?.connected);
//! # Ok::<(), osis::Error>(())
//! ```
//!
//! A call that waits for another node is `async`, works on any runtime or none, and lasts until it is
//! done or dropped: to give up, wrap it in your runtime's timeout. Dropping one leaves nothing half
//! done. When it is known that it can never finish it fails instead (`Network`, `Closed`).
//!
//! What you write reaches the others by itself. To know when it has, watch the `status` of the thing, or of the node root for
//! everything here, until it is `Synced`:
//! ```no_run
//! # use osis::{Osis, SyncState};
//! # use std::time::Duration;
//! # fn demo(db: Osis) {
//! let (tx, rx) = std::sync::mpsc::channel();
//! let _watch = db.watch(move |w| {
//!     if w.read(|r| r.status(r.node_root())).is_ok_and(|s| s.state == SyncState::Synced) {
//!         let _ = tx.send(());
//!     }
//! });
//! match rx.recv_timeout(Duration::from_secs(10)) {
//!     Ok(()) => println!("every other node has it"),
//!     Err(_) => println!("not yet"),
//! }
//! # }
//! ```
//!
//! # Sharing
//! A role says who may; sync says where the data goes. `set_role` makes an actor's role on a thing what you say: gives, changes or revokes it. To be given one an actor
//! has to be known here, as one that took up a role on something this node reads is. A link needs nobody known: those who redeem one and its sharer know
//! each other from then on. `redeem` returns once the role is there; what is on the thing comes after, as sync brings it. A role of `ActorId::PUBLIC` is everyone's (`Osis::set_role` says what that lets a stranger do).
//! `locator` hands out where to find a thing: nothing tells a grantee of its grant.
//! ```
//! # use osis::{Grant, Osis, Role, RoleOpts};
//! let db = Osis::in_memory(None)?;
//! let mut w = db.write();
//! let (g, team) = (w.create(db.actor(), None)?, w.create(db.actor(), None)?);
//! # w.at(db.node_root(), osis::core::HOLDS).add(&osis::Strong(g))?;
//! # w.at(db.node_root(), osis::core::HOLDS).add(&osis::Strong(team))?;
//! w.at(g, osis::core::NAME).set(&"Trip".to_string())?;
//! w.commit()?;
//! // only an actor is granted a role: those with a role on the team act as this one
//! let us = db.make_actor(team)?;
//! let reader = Grant { role: Role::Read, may_grant: false, history: true };
//! db.set_role(g, us, Some(reader), RoleOpts::default())?;
//! assert_eq!(db.at(g, osis::core::GRANTS).get()?.unwrap()[&us], reader);
//! db.set_role(g, us, None, RoleOpts::default())?;
//! # Ok::<(), osis::Error>(())
//! ```
//!
//! **To share many things at once**, mint them with one actor: whoever has a role on the thing it is the actor of has it on all of
//! them, those to come too. A commit is by one actor, and what is minted has to be held by something in the same write. So they
//! are held from a thing that is minted with that actor too, and that one from the team:
//! ```
//! # use osis::{Osis, Strong, core::HOLDS};
//! # let db = Osis::in_memory(None)?;
//! # let mut w = db.write();
//! # let team = w.create(db.actor(), None)?;
//! # w.at(db.node_root(), HOLDS).add(&Strong(team))?;
//! # w.commit()?;
//! let us = db.make_actor(team)?;
//! let mut w = db.write(); // by the team's actor
//! let home = w.create(us, None)?;
//! w.at(db.node_root(), HOLDS).add(&Strong(home))?;
//! w.commit()?;
//! let mut w = db.write(); // by this node, who is the team's admin
//! w.at(team, HOLDS).add(&Strong(home))?;
//! w.commit()?;
//! // and from then on, by whoever has write on the team:
//! let mut w = db.write();
//! let photo = w.create(us, None)?;
//! w.at(home, HOLDS).add(&Strong(photo))?;
//! w.commit()?;
//! # Ok::<(), osis::Error>(())
//! ```
//! A library makes this arrangement for people, their nodes and their teams (osis-account, `Realm`).
//!
//! Two admins who revoke each other without having seen the other's revoke start a fork that
//! every node settles for itself. Its own revoke counts for it, else what it read before the fork came. Where that
//! says nothing, as at a node that got both at once, reads and writes of the thing, and of what it holds a role on, fail
//! `Pending`, and a `fork` notification (`core::NOTIFICATION`) tells of it. `forks` lists what makes each fork and who
//! would hold a role by it, `choose_side` picks one, there or anywhere else. One of the two who picks
//! the other's ends it for everybody.
//!
//! Lowering or revoking a role writes at once. It keeps what this node and every other writer had
//! received of the actor's work by then: their nodes vouch for it by themselves. What reached none is undone, and a new grant
//! brings none of it back. To keep more, wait first until the thing is synced, for as long as you care to.
//!
//! # Using a node from another program
//! A client is a program that uses a node from outside its process, maybe from another computer. It has no store of its own:
//! `Osis::connect` gives it a handle that reads and writes at the node as if the node were here.
//!
//! What a client may do is what its actor is granted. It is the actor of a thing made for it, and `core::CLIENTS` of the
//! node root says who proves to be it, by the hash of a secret:
//! ```no_run
//! # use osis::{Login, Osis, Secret, Strong, Weak, core, p};
//! # async fn demo(node: &Osis, addr: osis::Address) -> osis::Result<()> {
//! let root = node.node_root();
//! let mut w = node.write();
//! let thing = w.create(node.actor(), None)?;
//! w.at(root, core::HOLDS).add(&Strong(thing))?;
//! w.commit()?;
//! let (actor, secret) = (node.make_actor(thing)?, Secret::random());
//! let mut w = node.write();
//! w.at(root, core::CLIENTS).path(p![actor]).set(&core::Client { secret_hash: secret.hash(), until: None, thing: Weak(thing) })?;
//! w.commit()?;
//! // in the other program, which was handed `addr` and `secret`:
//! let client = Osis::connect(&Login::Client { at: addr, secret }).await?;
//! assert_eq!(client.actor(), actor);
//! // and to shut it out again, at once:
//! node.destroy(thing)?;
//! # Ok(()) }
//! ```
//! The entry comes last, and what the client is granted after that: cut short before, this leaves a thing that lets nobody in.
//!
//! # Signals
//! A signal (its name has a `~`) has no current value: it is fired (`fire`), not written, and its fires are heard
//! (`on_fire`) and in the `history`, not read.
//! Each fire is a commit `on_fire` hears once where it applies. An ephemeral one (`+~`)
//! reaches only the nodes connected now that read the thing, and nobody holds it: `on_fire`
//! hears it as it was fired, and no page shows it. Otherwise each fire is in the `history` for as
//! long as its thing's setting (`core::RETENTION`) keeps the key's history, and a purge removes
//! one; a fire the setting keeps no history for is `Invalid`; a revert leaves it.
//! ```
//! # use osis::{Osis, Body};
//! # use osis::internals::note;
//! # let db = Osis::in_memory(None)?;
//! # let mut w = db.write();
//! # let t = w.create(db.actor(), None)?;
//! # w.at(db.node_root(), osis::core::HOLDS).add(&osis::Strong(t))?;
//! # w.commit()?;
//! let (tx, rx) = std::sync::mpsc::channel();
//! let _hearing = db.on_fire(t, note::RING, move |c| {
//!     if let Ok(c) = c { let _ = tx.send(c.at(t, note::RING).map(|p| p.body)); }
//! });
//! let mut w = db.write();
//! w.at(t, note::RING).fire(&"dinner".into())?;
//! w.commit()?;
//! assert_eq!(rx.recv().unwrap(), Some(Body::Value(Some("dinner".into()))));
//! # Ok::<(), osis::Error>(())
//! ```
//!
//! A durable fire can be replaced by its author (`replace`): it then reads as its newest
//! replacement, in its place and under its own ID. `Scope::Commit` has the fire as it was written and each replacement after
//! it, so the newest there is how it reads now, as a reply that quotes it wants it. `Purge::Commit` of the fire deletes them all.
//! ```
//! # use osis::{Osis, Body, Scope, Start};
//! # use osis::internals::note;
//! # let db = Osis::in_memory(None)?;
//! # let mut w = db.write();
//! # let t = w.create(db.actor(), None)?;
//! # w.at(db.node_root(), osis::core::HOLDS).add(&osis::Strong(t))?;
//! # w.commit()?;
//! // the thing keeps its fires for good
//! let keep = osis::core::RetentionEntry { history: Some(osis::History::Forever), ..Default::default() };
//! let mut w = db.write();
//! w.at(t, osis::core::RETENTION).set(&osis::core::RetentionSetting { default: Some(keep), ..Default::default() })?;
//! w.commit()?;
//! let mut w = db.write();
//! w.at(t, note::SAID).fire(&"helo".into())?;
//! let msg = w.commit()?.unwrap();
//! let mut w = db.write();
//! w.at(t, note::SAID).replace(msg, &"hello".into())?;
//! w.commit()?;
//! let shown = db.history(&Scope::Aspects(vec![(t, note::SAID.name())]), Start::Newest, 10)?.items.remove(0);
//! let part = shown.at(t, note::SAID).unwrap();
//! assert_eq!((shown.id, part.body), (msg, Body::Value(Some("hello".into()))));
//! assert!(part.edited.is_some());
//! assert_eq!(db.history(&Scope::Commit(msg), Start::Oldest, 10)?.items.len(), 2);
//! # Ok::<(), osis::Error>(())
//! ```
//!
//! # Large values and text
//! A read fails `TooLarge` when it would hold too much at once, rather than run out
//! of memory: read a large string or blob by `stream`, a large collection by path.
//! ```
//! # use osis::Osis;
//! # use osis::internals::note;
//! # use std::io::Read;
//! # let db = Osis::in_memory(None)?;
//! # let mut w = db.write();
//! # let t = w.create(db.actor(), None)?;
//! # w.at(db.node_root(), osis::core::HOLDS).add(&osis::Strong(t))?;
//! # w.commit()?;
//! let mut w = db.write();
//! w.at(t, note::PHOTO).set(&b"some bytes".to_vec())?;
//! w.commit()?;
//! let mut s = String::new();
//! db.at(t, note::PHOTO).stream()?.unwrap().read_to_string(&mut s).unwrap();
//! assert_eq!(s, "some bytes");
//! # Ok::<(), osis::Error>(())
//! ```
//!
//! # Errors
//! One `Error`, with stable categories. Roles are checked before a write is signed, so a write that
//! fails here was never sent. What another node does wrong is a notification (`core::NOTIFICATION`), never an error.
//! ```
//! # use osis::{Osis, Error};
//! let a = Osis::in_memory(None)?;
//! let b = Osis::in_memory(None)?;
//! let mut w = a.write();
//! w.at(b.node_root(), osis::core::NAME).set(&"x".into())?;
//! assert!(matches!(w.commit(), Err(Error::UnknownThing(_))));
//! # Ok::<(), osis::Error>(())
//! ```
#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod backlinks;
mod commit_id;
mod error;
mod handle;
#[doc(hidden)]
pub mod internals;
mod keys;
mod large;
mod manual_net;
mod net;
mod notification;
mod port;
mod forks;
mod read;
mod retention;
mod secret;
mod share;
mod syncing;
mod thin;
mod commits;
mod value_type;
mod watch;
mod write;

pub use backlinks::Backlink;
pub use commit_id::{CommitId, Place, Start};
pub use error::{Error, Result};
pub use forks::Taking;
pub use handle::{Osis, Reads};
pub use net::Net;
pub use keys::{AnyKey, Schema, core};
pub use large::Stream;
pub use read::{At, Grant};
pub use retention::History;
pub use secret::Secret;
pub use share::{Address, Link, LinkOpts, RoleOpts};
pub use syncing::{Status, SyncState};
pub use thin::Login;
pub use commits::{Body, Commit, Page, Part, Scope};
pub use value_type::{Case, Field, Shape, Type};
pub use watch::{Hearing, Watch};
pub use write::{Purge, Write, WriteAt};

pub use osis_base::{ActorId, Ak, Float, Ref, Role, Strong, Tid, Value, ValueMap, ValueSet, Weak};
pub use osis_base::{AkError, Time, ActorIdParseError, TidParseError};
pub use osis_schema::{Aspect, CaseId, Codec, FieldId, Key, Path, PathError, PathErrorKind, PurgeBy, Signal, Step, p};

/// What code generated from a schema (`osis schema gen`) refers to: `use osis::generated as
/// osis_schema;` beside the `include!`.
#[doc(hidden)]
pub mod generated {
    pub use osis_schema::{Aspect, CaseId, Codec, FieldId, Signal, StaticSchema, codec_enum, codec_struct, ids, named_type};

    /// The value types generated code names.
    pub mod osis_base {
        pub use osis_base::{ActorId, Float, Ref, Strong, Tid, Value, Weak};
    }
}
