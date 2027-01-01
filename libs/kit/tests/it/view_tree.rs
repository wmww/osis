//! The view tree with kit alone: a small app's home, no app facets.
use osis::core::NAME;
use osis::Tid;
use osis_kit::facets::create;
use osis_kit::store::{Data, Registry, start_setting};
use osis_kit::view::{Block, WindowState};
use osis_kit::views::page;

/// A fresh node with an account, home taking kit's setting.
pub(crate) fn data() -> Data {
    data_on(osis::internals::Opening::memory())
}

/// `data`, its nodes marked by this thread alone, where it calls `settle`.
pub(crate) fn data_marked_late() -> Data {
    let mut o = osis::internals::Opening::memory();
    o.app.internals.pump = true;
    data_on(o)
}

fn data_on(o: osis::internals::Opening) -> Data {
    let db = osis::internals::create(o).unwrap();
    let home = osis_account::Account::make(&db).unwrap().home();
    // home's strongs are what undoing a delete writes back
    let mut w = db.write();
    start_setting(&mut w, home).unwrap();
    w.commit().unwrap();
    Data::new(db, Registry::kit())
}

/// Names `t` `n`, in a commit of its own.
pub(crate) fn name(d: &Data, t: Tid, n: &str) {
    let mut w = d.db.write();
    w.at(t, NAME).set(&n.to_string()).unwrap();
    w.commit().unwrap();
}

/// A new note named `n`.
pub(crate) fn note(d: &Data, n: &str) -> Tid {
    let t = d.create_note().unwrap();
    name(d, t, n);
    t
}

fn view_type(d: &Data, t: Tid) -> String {
    let w = WindowState::default();
    let n = page(&osis_kit::testing::cx(d, &w, false), t).unwrap();
    n.children.iter().find(|c| !matches!(c.spec.view_type.as_str(), "bar" | "chrome")).unwrap().spec.view_type.clone()
}

/// With kit alone a note opens as a note and an unknown thing as raw.
#[test]
fn kit_alone_opens_things() {
    let d = data();
    let t = d.create_note().unwrap();
    assert_eq!(view_type(&d, t), "note");
    let home = d.home().unwrap();
    let mut w = d.db.write();
    let u = w.create(d.me().unwrap(), None).unwrap();
    w.at(home, osis::core::HOLDS).add(&osis::Strong(u)).unwrap();
    w.at(u, osis::DynamicAspectKey::untyped(osis::Ak::new("x:y.0").unwrap())).set(&osis::Value::Int(1)).unwrap();
    w.commit().unwrap();
    assert_eq!(view_type(&d, u), "raw");
}

/// The opener's chrome is a node of its own, separate from the content.
#[test]
fn chrome_is_not_content() {
    let d = data();
    let t = create(&d, "tag").unwrap();
    name(&d, t, "T");
    let wn = WindowState::default();
    let n = page(&osis_kit::testing::cx(&d, &wn, false), t).unwrap();
    assert!(n.children.iter().any(|c| c.spec.view_type == "chrome"));
    let content = n.children.iter().find(|c| c.spec.view_type == "collection").unwrap();
    assert!(content.out.blocks.iter().all(|b| !matches!(b, Block::Bar { .. } | Block::Tabs(_))));
}

/// Undo works on a thing kit created: an edit keeps what it replaces (`start_setting`). A delete
/// releases the thing: it has no undo.
#[test]
fn undo_works_on_a_kit_created_thing() {
    let d = data();
    let t = note(&d, "one");
    name(&d, t, "two");
    assert!(d.undo(t).unwrap());
    assert_eq!(d.name(t).unwrap(), "one");
    d.delete(t).unwrap();
    assert!(!d.things().unwrap().contains(&t));
}

/// A thing made here from an offer is to have its title typed in: the field to type in next
/// names that, and the thing's page has the field.
#[test]
fn a_new_things_title_is_the_field_to_type_in() {
    use osis_kit::view::{Act, Action, Input, TYPE_IN, UseOffer};
    let d = data();
    let w = WindowState::default();
    UseOffer("note", None).run(&Act::new(&d, &w), &Input::Press).unwrap();
    let t = d.opened().unwrap().unwrap();
    assert_eq!(w.graph.peek(TYPE_IN), Some((t, NAME.name())));
    let n = page(&osis_kit::testing::cx(&d, &w, false), t).unwrap();
    assert!(n.blocks().iter().any(|b| matches!(b, Block::Editor { thing, ak, .. } if *thing == t && ak == NAME.name().as_str())));
}
