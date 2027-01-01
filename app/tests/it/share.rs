//! Two accounts (commits delivered by hand, as in `sync`): who can see a thing, tagging (adds or
//! nests only: sharing a tag grants it a role on each note, notes/tags.md, Sharing a tag), undo across accounts.
use osis_kit::testing::osis;
use osis::core::NAME;
use osis::Role;
use osis_kit::store::Data;
use crate::common::{clock, node};
use osis_kit::view::WindowState;

fn visibility(d: &Data, t: osis::Tid) -> osis::Result<osis_kit::facets::about::Visibility> {
    let w = WindowState::default();
    osis_kit::facets::about::visibility(&osis_kit::testing::cx(d, &w, false), t)
}

fn sync(a: &Data, b: &Data) {
    crate::common::sync(osis(a), osis(b));
}

/// Alice and Bob, two accounts, each with a home; each holds the other's commits.
fn two_people() -> (Data, Data) {
    let clock = clock();
    let a = osis_app::store::data(node(1, &clock)).unwrap();
    let b = osis_app::store::data(node(2, &clock)).unwrap();
    a.home().unwrap();
    b.home().unwrap();
    sync(&a, &b);
    (a, b)
}

/// `d` accepts `t`, granted to it: its home holds it (a node writes only what it holds,
/// spec/sync-set.md §2 Writing), and a sync brings what it now reaches (`Osis::set_role`: a told actor
/// reaches the thing once it holds it).
fn accept(d: &Data, other: &Data, t: osis::Tid) {
    let mut w = d.write();
    w.at(d.home().unwrap(), osis::core::HOLDS).add(&osis::Strong(t)).unwrap();
    w.commit().unwrap();
    sync(d, other);
}

/// A tag Alice made in the app and shared with Bob (`role`), and its actor, whom what is in it is shared with.
fn shared_tag(a: &Data, b: &Data, role: Role) -> (osis::Tid, osis::ActorId) {
    let tag = osis_kit::facets::create(a, "tag").unwrap();
    // the tests share notes with it, which the app does not do yet
    let actor = osis(a).make_actor(tag).unwrap();
    osis(a).set_role(tag, crate::common::account(osis(b)).unwrap(), crate::common::full(role), Default::default()).unwrap();
    (tag, actor)
}

/// Tagging adds to a tag and shares nothing, even into a shared tag: the thing stays "Only you" and
/// Bob cannot see it (sharing a tag grants it a role on each note, which the app does not do yet).
#[test]
fn tagging_shares_nothing() {
    let (a, b) = two_people();
    let (shared, _) = shared_tag(&a, &b, Role::Read);
    let n = osis_kit::facets::create(&a, "note").unwrap();
    a.add_tag(n, shared).unwrap();
    assert_eq!(a.tags_of(n).unwrap(), vec![shared]);
    assert_eq!(visibility(&a, n).unwrap().who(), "Only you");
    sync(&a, &b);
    assert_eq!(b.db.role(n).unwrap(), None);
    a.remove_tag(n, shared).unwrap();
    assert!(a.tags_of(n).unwrap().is_empty());
}

/// A shared tag shows its reader what they may read, and leaves out what it was never shared with: no
/// untitled tile that opens nothing.
#[test]
fn a_shared_tag_leaves_out_what_its_reader_cannot_read() {
    let (a, b) = two_people();
    let (tag, actor) = shared_tag(&a, &b, Role::Read);
    let (shown, private) = (osis_kit::facets::create(&a, "note").unwrap(), osis_kit::facets::create(&a, "note").unwrap());
    osis(&a).set_role(shown, actor, crate::common::full(Role::Read), Default::default()).unwrap();
    for n in [shown, private] {
        a.add_tag(n, tag).unwrap();
    }
    sync(&a, &b);
    accept(&b, &a, tag);
    assert_eq!(b.holds(tag).unwrap().len(), 2, "Bob reads both references");
    assert_eq!(b.tag_contents(tag).unwrap().1, [shown]);
    assert_eq!(a.tag_contents(tag).unwrap().1.len(), 2);
}

/// Who can see a thing shared through someone else's tag (here a grant given by hand): Bob's
/// note in Alice's tag names Alice (the tag's mint admin); Alice's note shared with Bob and
/// accepted names her (its mint admin).
#[test]
fn visibility_through_someone_elses_tag() {
    let (a, b) = two_people();
    let (tag, actor) = shared_tag(&a, &b, Role::Write);
    sync(&a, &b);
    accept(&b, &a, tag);
    let nb = osis_kit::facets::create(&b, "note").unwrap();
    b.add_tag(nb, tag).unwrap();
    osis(&b).set_role(nb, actor, crate::common::full(Role::Write), Default::default()).unwrap();
    let r = visibility(&b, nb).unwrap();
    assert_eq!((r.people.len(), r.via.clone()), (1, vec![tag]), "{r:?}");
    assert_ne!(r.who(), "Only you");
    let na = osis_kit::facets::create(&a, "note").unwrap();
    osis(&a).set_role(na, crate::common::account(osis(&b)).unwrap(), crate::common::full(Role::Read), Default::default()).unwrap();
    sync(&a, &b);
    accept(&b, &a, na);
    assert_eq!(visibility(&b, na).unwrap().people.len(), 1, "Alice, its mint admin");
}

/// What a sharer's node keeps of a link is no thing of theirs: it is listed nowhere and raw shows nothing of it.
#[test]
fn what_keeps_a_link_is_no_thing_of_the_users() {
    let (a, _) = two_people();
    let (t, home) = (osis_kit::facets::create(&a, "note").unwrap(), a.home().unwrap());
    let (things, held) = (a.things().unwrap(), a.strongs(home).unwrap());
    assert!(things.contains(&t));
    osis(&a).make_link(t, Role::Read, home, Default::default()).unwrap();
    let kept: Vec<_> = a.strongs(home).unwrap().iter().copied().filter(|x| !held.contains(x)).collect();
    assert_eq!(kept.len(), 1, "the home holds what keeps it");
    assert_eq!(a.things().unwrap(), things);
    assert!(a.aspects(kept[0]).unwrap().is_empty());
}

/// Who can see it is who may read it: whoever has an open link, everyone once it is public, and not a node
/// keeping it in a blind store.
#[test]
fn visibility_is_who_may_read() {
    let (a, b) = two_people();
    let t = osis_kit::facets::create(&a, "note").unwrap();
    let who = || visibility(&a, t).unwrap().who();
    osis(&a).set_role(t, crate::common::account(osis(&b)).unwrap(), crate::common::full(Role::Sync), Default::default()).unwrap();
    assert_eq!(who(), "Only you");
    osis(&a).make_link(t, Role::Read, a.home().unwrap(), Default::default()).unwrap();
    assert_eq!(who(), "You, anyone with the link");
    osis(&a).set_role(t, osis::ActorId::PUBLIC, crate::common::full(Role::Read), Default::default()).unwrap();
    assert_eq!(who(), "You, anyone with the link, everyone");
}

/// What a reader opens offers nothing that would change it: no field to type in, nothing to add
/// and no undo. Once he may write, it does.
#[test]
fn a_reader_is_offered_no_change() {
    use osis_kit::view::Block;
    let (a, b) = two_people();
    let account = crate::common::account(osis(&b)).unwrap();
    for kind in ["note", "event", "person", "chat"] {
        let t = match kind {
            "chat" => {
                let c = osis_chat::create(osis(&a), &Default::default(), a.me().unwrap(), a.home().unwrap()).unwrap();
                osis_app::facets::log::send(&a, c, "", "a message", None).unwrap();
                c
            }
            _ => osis_kit::facets::create(&a, kind).unwrap(),
        };
        a.commit(|w| {
            w.at(t, NAME).set(&"Plan".to_string())?;
            w.at(t, osis::core::BODY).set(&"text".to_string())
        })
        .unwrap();
        // what would change the thing (a tag is the viewer's own)
        let changes = || {
            let w = WindowState::default();
            let n = osis_kit::views::page(&osis_kit::testing::cx(&b, &w, false), t).unwrap();
            let blocks = n.blocks();
            let of = |x: &Block| match x {
                Block::Editor { ak, .. } => vec![ak.clone()],
                Block::Form { rows, .. } => rows.iter().filter(|r| r.save.is_some()).map(|r| r.label.clone()).collect(),
                Block::Chips(c) => c.iter().filter(|c| c.press.is_some() && c.label != "Tag").map(|c| c.label.clone()).collect(),
                Block::List(l) => l.entries().flat_map(|e| &e.actions).map(|c| c.label.clone()).collect(),
                _ => Vec::new(),
            };
            blocks.iter().flat_map(|x| of(x)).collect::<Vec<_>>()
        };
        osis(&a).set_role(t, account, crate::common::full(Role::Read), Default::default()).unwrap();
        sync(&a, &b);
        accept(&b, &a, t);
        assert_eq!(b.db.role(t).unwrap(), Some(Role::Read));
        assert_eq!(changes(), Vec::<String>::new(), "{kind}");
        osis(&a).set_role(t, account, crate::common::full(Role::Write), Default::default()).unwrap();
        sync(&a, &b);
        assert!(changes().iter().any(|c| c == "Add"), "{kind}: {:?}", changes());
    }
}

/// Undo takes back only my own changes: not a thing's creation (that would release it as a
/// side effect), and never Bob's edit of a thing we share.
#[test]
fn undo_is_mine_and_keeps_the_thing() {
    let (a, b) = two_people();
    let (tag, actor) = shared_tag(&a, &b, Role::Write);
    let n = osis_kit::facets::create(&a, "note").unwrap();
    assert!(!a.undo(n).unwrap(), "nothing to undo on a new thing");
    assert!(a.things().unwrap().contains(&n));
    a.add_tag(n, tag).unwrap();
    osis(&a).set_role(n, actor, crate::common::full(Role::Write), Default::default()).unwrap();
    let mut w = a.write();
    w.at(n, NAME).set(&"mine".to_string()).unwrap();
    w.commit().unwrap();
    assert!(a.undo(n).unwrap());
    assert_eq!(a.name(n).unwrap(), "");
    assert!(!a.undo(n).unwrap(), "back at the creation");
    assert!(a.things().unwrap().contains(&n) && a.tags_of(n).unwrap() == vec![tag]);
    let mut w = a.write();
    w.at(n, NAME).set(&"alice".to_string()).unwrap();
    w.commit().unwrap();
    sync(&a, &b);
    accept(&b, &a, tag);
    let mut w = b.write();
    w.at(n, NAME).set(&"bob".to_string()).unwrap();
    w.commit().unwrap();
    sync(&a, &b);
    assert_eq!(a.name(n).unwrap(), "bob");
    let _ = a.undo(n);
    assert_eq!(a.name(n).unwrap(), "bob", "Bob's change stays");
    // a created tag keeps its place too
    let t = osis_kit::facets::create(&a, "tag").unwrap();
    assert!(!a.undo(t).unwrap());
    assert!(a.is_scope(t).unwrap());
    assert!(a.all_tags().unwrap().contains(&t));
}

/// "Edited" counts content changes, not sharing; a clock running ahead cannot date it ahead.
#[test]
fn edited_time() {
    let (a, b) = two_people();
    let n = osis_kit::facets::create(&a, "note").unwrap();
    let made = a.changed(n).unwrap().unwrap();
    let (tag, actor) = shared_tag(&a, &b, Role::Read);
    a.add_tag(n, tag).unwrap();
    osis(&a).set_role(n, actor, crate::common::full(Role::Read), Default::default()).unwrap();
    assert_eq!(a.changed(n).unwrap(), Some(made), "a strong or a grant is not an edit");
}

/// Tagging a tag nests it; removing un-nests.
#[test]
fn tagging_a_tag_nests_it() {
    let (a, _b) = two_people();
    let inner = osis_kit::facets::create(&a, "tag").unwrap();
    let deeper = osis_kit::facets::create(&a, "tag").unwrap();
    let n = osis_kit::facets::create(&a, "note").unwrap();
    a.add_tag(n, inner).unwrap();
    a.add_tag(deeper, inner).unwrap();
    assert_eq!(a.tags_of(deeper).unwrap(), vec![inner]);
    assert_eq!(a.tag_contents(inner).unwrap(), (vec![deeper], vec![n]));
    a.remove_tag(deeper, inner).unwrap();
    assert!(a.tag_contents(inner).unwrap().0.is_empty(), "un-nested");
}

/// A tag somebody lets the viewer only read is offered neither to put a thing in nor to take one out of.
#[test]
fn a_tag_not_writable_is_not_offered() {
    use osis_kit::view::{Act, Block};
    let (a, b) = two_people();
    let (tag, actor) = shared_tag(&a, &b, Role::Read);
    a.commit(|w| w.at(tag, NAME).set(&"Theirs".to_string())).unwrap();
    let n = osis_kit::facets::create(&a, "note").unwrap();
    osis(&a).set_role(n, actor, crate::common::full(Role::Read), Default::default()).unwrap();
    a.add_tag(n, tag).unwrap();
    sync(&a, &b);
    accept(&b, &a, tag);
    let own = osis_kit::facets::create(&b, "note").unwrap();
    let chips = |t: osis::Tid| {
        let w = WindowState::default();
        Act::new(&b, &w).set_state(osis_kit::schema::PICKING, &format!("page:{t}/chrome"), &true).unwrap();
        let page = osis_kit::views::page(&osis_kit::testing::cx(&b, &w, false), t).unwrap();
        page.blocks().into_iter().filter_map(|b| if let Block::Chips(c) = b { Some(c.clone()) } else { None }).flatten().filter(|c| c.label == "Theirs").map(|c| c.remove.is_some()).collect::<Vec<_>>()
    };
    assert_eq!(chips(n), [false], "it is in it, and cannot be taken out");
    assert_eq!(chips(own), Vec::<bool>::new());
}

/// A tag whose three admins revoked each other in a ring waits, at whoever hears of it, for a side to be chosen: it is
/// listed with why, its page says so, and everything else shows as before.
#[test]
fn a_thing_pending_on_a_fork_stands_in_nobodys_way() {
    use osis_kit::view::Block;
    let clock = clock();
    let [a, b, d, c] = [1, 2, 3, 4].map(|s| osis_app::store::data(node(s, &clock)).unwrap());
    for (x, y) in [(&a, &b), (&a, &d), (&b, &d), (&a, &c)] {
        sync(x, y);
    }
    let tag = osis_kit::facets::create(&a, "tag").unwrap();
    for (x, role) in [(&b, Role::Admin), (&d, Role::Admin), (&c, Role::Write)] {
        osis(&a).set_role(tag, x.me().unwrap(), crate::common::full(role), Default::default()).unwrap();
        sync(&a, x);
        accept(x, &a, tag);
    }
    [&b, &d].into_iter().for_each(|x| sync(&a, x));
    let mine = osis_kit::facets::create(&c, "note").unwrap();
    for (x, y) in [(&a, &b), (&b, &d), (&d, &a)] {
        osis(x).set_role(tag, y.me().unwrap(), None, Default::default()).unwrap();
    }
    [&a, &b, &d].into_iter().for_each(|x| crate::common::deliver(osis(x), osis(&c)));
    assert!(matches!(c.db.at(tag, NAME).get(), Err(osis::Error::Pending(_))));
    let all = c.things().unwrap();
    assert!(all.contains(&mine) && all.contains(&tag));
    let w = WindowState::default();
    let cx = osis_kit::testing::cx(&c, &w, false);
    assert!(cx.summary(tag).unwrap().sub.contains("choose a side"));
    let page = osis_kit::views::page(&cx, tag).unwrap();
    assert!(page.find("bar").is_some_and(|b| matches!(b.out.blocks[..], [Block::Bar { .. }])), "{page:#?}");
    assert!(page.blocks().iter().any(|b| matches!(b, Block::Unshown(e) if e.contains("choose a side"))), "{page:#?}");
    // (what is shared names who sees it, and a calendar asks each thing what it replaces)
    osis(&c).set_role(mine, a.me().unwrap(), crate::common::full(Role::Read), Default::default()).unwrap();
    let event = osis_kit::facets::create(&c, "event").unwrap();
    for t in [mine, event] {
        let others = osis_kit::views::page(&cx, t).unwrap();
        assert!(!others.blocks().iter().any(|b| matches!(b, Block::Unshown(_))), "{others:#?}");
    }
    assert!(osis_app::facets::event_time::overridden(&c).is_ok());
}

/// What is left of a thing one was put out of does not say that nobody else sees it.
#[test]
fn a_copy_kept_says_so() {
    let (a, b) = two_people();
    let n = osis_kit::facets::create(&a, "note").unwrap();
    let person = crate::common::account(osis(&b)).unwrap();
    osis(&a).set_role(n, person, crate::common::full(Role::Read), Default::default()).unwrap();
    sync(&a, &b);
    accept(&b, &a, n);
    osis(&a).set_role(n, person, None, osis::RoleOpts { keep_copy: Some(true), ..Default::default() }).unwrap();
    sync(&a, &b);
    assert!(b.things().unwrap().contains(&n) && b.db.role(n).unwrap().is_none());
    let w = WindowState::default();
    let page = osis_kit::views::page(&osis_kit::testing::cx(&b, &w, false), n).unwrap();
    let labels: Vec<_> = page.blocks().into_iter().filter_map(|b| if let osis_kit::view::Block::Chips(c) = b { Some(c.clone()) } else { None }).flatten().map(|c| c.label).collect();
    assert!(labels.iter().any(|l| l.starts_with("Your copy")) && !labels.iter().any(|l| l == "Only you"), "{labels:?}");
}
