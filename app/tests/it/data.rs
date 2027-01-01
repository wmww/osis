//! The account's state over an in-memory node.
use osis_kit::testing::osis;
use osis::core::{NAME, TAG};
use osis_kit::store::Data;
use osis_kit::view::search::{search, snippet};
use osis_kit::view::WindowState;
use osis_kit::views::page;

use crate::common::data;

fn view_of(d: &Data, t: osis::Tid) -> String {
    let w = WindowState::default();
    let cx = osis_kit::testing::cx(d, &w, false);
    let n = page(&cx, t).unwrap();
    n.children.iter().find(|c| c.spec.view_type != "bar").map(|c| c.spec.view_type.clone()).unwrap()
}

pub fn found(d: &Data, q: &str) -> osis_kit::view::search::Found {
    let w = WindowState::default();
    search(&osis_kit::testing::cx(d, &w, false), q).unwrap()
}

/// Home is the account, with no `tag.0`, holding the four seeds, which start as the favorites.
#[test]
fn home_and_seeds() {
    let d = data();
    let home = d.home().unwrap();
    assert_eq!(home, crate::common::home(osis(&d)).unwrap());
    assert_eq!(d.db.at(home, TAG).get().unwrap(), None);
    assert_eq!(d.collections().unwrap().len(), 4);
    let favs: Vec<String> = d.favorites().unwrap().iter().map(|t| d.name(*t).unwrap()).collect();
    assert_eq!(favs, ["Calendar", "People", "Tags", "Recent"]);
    assert_eq!(view_of(&d, d.favorites().unwrap()[0]), "collection");
}

#[test]
fn create_open_favorite_delete() {
    let d = data();
    assert_eq!(d.opened().unwrap(), None);
    let t = d.create_note().unwrap();
    assert_eq!(d.opened().unwrap(), Some(t), "a new note opens");
    assert_eq!(view_of(&d, t), "note");
    assert!(d.things().unwrap().contains(&t));
    d.toggle_favorite(t).unwrap();
    assert_eq!(d.favorites().unwrap().last(), Some(&t));
    let before = d.favorites().unwrap();
    let n = before.len();
    crate::common::drag(&d, n - 1, 0).unwrap();
    assert_eq!(d.favorites().unwrap().first(), Some(&t));
    crate::common::drag(&d, 0, 2).unwrap();
    let mut want = before.clone();
    want.pop();
    want.insert(2, t);
    assert_eq!(d.favorites().unwrap(), want, "moved to the middle");
    crate::common::drag(&d, 2, n - 1).unwrap();
    assert_eq!(d.favorites().unwrap(), before, "and back to the end");
    d.set_open(None).unwrap();
    assert_eq!(d.opened().unwrap(), None);
    d.set_open(Some(t)).unwrap();
    d.delete(t).unwrap();
    assert_eq!(d.opened().unwrap(), None, "deleting the open thing goes home");
    assert!(!d.favorites().unwrap().contains(&t), "a deleted favorite is skipped");
    assert!(!d.things().unwrap().contains(&t) && d.held_by(t).unwrap().is_empty(), "nothing holds it");
}

/// A thing favorited twice in one list (two nodes at once) shows once, and dragging it to the end
/// puts it at the end, whichever of its entries comes first.
#[test]
fn favorite_twice_then_moved() {
    use osis_kit::schema::FAVORITES;
    let d = data();
    let home = d.home().unwrap();
    let (n, m, k) = (d.create_note().unwrap(), d.create_note().unwrap(), d.create_note().unwrap());
    let base = d.db.at(home, FAVORITES).get().unwrap().unwrap_or_default();
    let mut list = base.clone();
    list.extend([n, m, n, k].map(osis::Weak));
    let mut w = d.write();
    w.at(home, FAVORITES).edit(&base, &list).unwrap();
    w.commit().unwrap();
    let f = d.favorites().unwrap();
    assert_eq!(f.iter().filter(|x| **x == n).count(), 1);
    d.move_favorite(n, &[]).unwrap();
    assert_eq!(d.favorites().unwrap().last(), Some(&n), "{:?}", d.favorites().unwrap());
}

/// Demo data once; tags, colours, contents and search over it.
#[test]
fn demo_and_search() {
    let d = data();
    assert!(osis_app::demo::add(&d).unwrap());
    assert!(!osis_app::demo::add(&d).unwrap(), "only once");
    let by_name = |n: &str| d.things().unwrap().iter().copied().find(|t| d.name(*t).unwrap() == n).unwrap();
    let garden = by_name("Garden");
    let home = by_name("Home");
    assert_eq!(view_of(&d, garden), "collection");
    assert_eq!(view_of(&d, by_name("Mara Okafor")), "person");
    assert_eq!(view_of(&d, by_name("Seed swap")), "event");
    let tomatoes = by_name("Tomato varieties");
    assert_eq!(view_of(&d, tomatoes), "note");
    assert_eq!(d.tags_of(tomatoes).unwrap(), vec![garden]);
    assert_eq!(d.color(tomatoes).unwrap().as_deref(), Some("#22c55e"), "a thing takes its tag's colour");
    let (subs, items) = d.tag_contents(home).unwrap();
    assert!(subs.contains(&garden) && !items.contains(&garden));
    let f = found(&d, "garden");
    assert_eq!(f.scopes, vec![garden]);
    assert!(f.mentions.iter().any(|(t, _)| *t == tomatoes), "\"Gardener's Delight\"");
    assert!(f.in_scopes.contains(&by_name("Compost notes")), "things in a matching tag");
    let f = found(&d, "walnut");
    assert_eq!(f.mentions.len(), 2, "a body and a contact note: {:?}", f.mentions);
    assert!(found(&d, "  ").is_empty());
}

#[test]
fn snippets() {
    assert_eq!(snippet("hello world", "wor").as_deref(), Some("hello world"));
    assert_eq!(snippet("a\nb", "b").as_deref(), Some("a · b"));
    assert_eq!(snippet("abc", "x"), None);
    assert!(snippet("ΟΔΟΣ ΚΑΙ", &osis_kit::view::search::fold("ΟΔΟΣ")).is_some());
    assert!(snippet("İzmir", &osis_kit::view::search::fold("İZMİR")).is_some());
}

/// The look is per account, on home: default until set.
#[test]
fn look_choice() {
    use osis_kit::schema::Mode;
    let d = data();
    d.home().unwrap();
    assert_eq!(d.look().unwrap(), (None, Mode::Auto));
    d.set_theme("velocity").unwrap();
    d.set_mode(Mode::Dark).unwrap();
    assert_eq!(d.look().unwrap(), (Some("velocity".into()), Mode::Dark));
}

/// Offers, tagging, untagging, visibility of a private thing, undo.
#[test]
fn offers_tags_visibility_undo() {
    use osis_kit::facets::{about::visibility, create};
    let d = data();
    assert_eq!(view_of(&d, create(&d, "event").unwrap()), "event");
    assert_eq!(view_of(&d, create(&d, "person").unwrap()), "person");
    let tag = create(&d, "tag").unwrap();
    assert_eq!(view_of(&d, tag), "collection");
    assert!(d.own_color(tag).unwrap().is_some(), "a new tag has a colour");
    assert_eq!(d.all_tags().unwrap(), vec![tag]);
    let n = create(&d, "note").unwrap();
    d.add_tag(n, tag).unwrap();
    assert_eq!(d.tags_of(n).unwrap(), vec![tag]);
    assert_eq!(d.tag_contents(tag).unwrap().1, vec![n]);
    let w = WindowState::default();
    let cx = osis_kit::testing::cx(&d, &w, false);
    assert_eq!(visibility(&cx, n).unwrap().who(), "Only you");
    assert_eq!(visibility(&cx, tag).unwrap().people, Vec::<String>::new());
    d.remove_tag(n, tag).unwrap();
    assert!(d.tags_of(n).unwrap().is_empty());
    assert!(d.things().unwrap().contains(&n), "still held by home");
    let mut w = d.write();
    w.at(n, NAME).set(&"changed".to_string()).unwrap();
    w.commit().unwrap();
    assert!(d.undo(n).unwrap());
    assert_eq!(d.name(n).unwrap(), "");
    assert!(d.edited(n).unwrap().starts_with("Edited "));
}

/// A thing in a tag of a realm the person is in is deleted from there too: each place is written by who may.
#[test]
fn a_thing_held_as_two_actors_is_deleted() {
    let d = data();
    let account = d.account().unwrap().unwrap();
    let club = osis_account::Realm::make(osis(&d), account.realm(), "club").unwrap();
    let n = d.create_note().unwrap();
    d.commit(|w| {
        let tag = w.create(club.actor(), None)?;
        w.at(club.home(), osis::core::HOLDS).add(&osis::Strong(tag))?;
        w.at(tag, osis::core::TAG).set(&osis::core::Tag { color: None })?;
        w.at(tag, osis::core::HOLDS).add(&osis::Strong(n))
    })
    .unwrap();
    assert_eq!(d.held_by(n).unwrap().len(), 2);
    d.delete(n).unwrap();
    assert!(d.held_by(n).unwrap().is_empty());
}
