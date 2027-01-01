//! The schema fallback view: rows from schema types, edits written at their paths.
use osis_kit::testing::osis;
use osis_kit::facets::fields::Edit;

#[test]
fn rows_and_edits() {
    let d = crate::common::data();
    let c = osis_kit::facets::create(&d, "person").unwrap();
    let rows = d.field_rows(c).unwrap();
    let find = |rows: &[osis_kit::facets::fields::Row], ak: &str, label: &str| rows.iter().find(|r| r.ak == ak && r.label == label).cloned().unwrap_or_else(|| panic!("{ak} {label} in {rows:#?}"));
    let given = find(&rows, "contact:names.0", "given");
    assert!(given.optional && given.edit == Edit::Text && given.value.is_empty());
    assert!(!rows.iter().any(|r| r.ak == "created.0" || r.ak == "holds.0"), "system aspects are hidden");
    d.set_field(c, &given, "Lena").unwrap();
    let rows = d.field_rows(c).unwrap();
    assert_eq!(find(&rows, "contact:names.0", "given").value, "Lena");
    d.set_field(c, &given, "").unwrap();
    assert_eq!(find(&d.field_rows(c).unwrap(), "contact:names.0", "given").value, "", "empty writes none");
    let name = find(&rows, "name.0", "name.0");
    d.set_field(c, &name, "Lena F").unwrap();
    assert_eq!(d.name(c).unwrap(), "Lena F");
    // an event: its start's wall time is an int row under the `at` case
    let e = osis_kit::facets::create(&d, "event").unwrap();
    let rows = d.field_rows(e).unwrap();
    let time = rows.iter().find(|r| r.ak == "event:start.0" && r.label == "time").unwrap().clone();
    assert_eq!(time.edit, Edit::Int);
    d.set_field(e, &time, "60000").unwrap();
    assert!(d.set_field(e, &time, "soon").is_err(), "not a number");
    // a collection's order is a payload-free enum, edited by case name
    let (_, v) = d.collections().unwrap()[0].clone();
    let rows = d.field_rows(v).unwrap();
    let order = rows.iter().find(|r| r.ak == "ui:collection.0" && r.label == "order").unwrap().clone();
    assert_eq!(order.edit, Edit::Case);
    assert!(d.set_field(v, &order, "nope").is_err());
}

#[test]
fn contact_form() {
    use osis_app::contact::{EMAILS, NAMES, ORG};
    use crate::common::save;
    use osis_app::facets::contact::contact_form;
    use osis_kit::view::FormRow;
    let d = crate::common::data();
    // a contact with no names or org yet: fields still save
    let c = osis_kit::facets::create(&d, "note").unwrap();
    let row = |label: &str| contact_form(&d, c).unwrap().into_iter().find(|r: &FormRow| r.label == label).unwrap();
    let valued = |v: &str| contact_form(&d, c).unwrap().into_iter().find(|r| r.value == v).unwrap();
    save(&d, &row("Title"), "Gardener").unwrap();
    assert_eq!(d.db.at(c, ORG).get().unwrap().unwrap().title, "Gardener");
    save(&d, &row("Given name"), "Theo").unwrap();
    assert_eq!(d.db.at(c, NAMES).get().unwrap().unwrap().given.as_deref(), Some("Theo"));
    let add = contact_form(&d, c).unwrap().into_iter().find(|r| r.placeholder == "Add an email").unwrap();
    save(&d, &add, "theo@example.org").unwrap();
    save(&d, &valued("theo@example.org"), "theo@posteo.se").unwrap();
    assert_eq!(d.db.at(c, EMAILS).get().unwrap().unwrap().into_keys().collect::<Vec<_>>(), vec!["theo@posteo.se".to_string()]);
    save(&d, &valued("theo@posteo.se"), "").unwrap();
    assert!(d.db.at(c, EMAILS).get().unwrap().unwrap_or_default().is_empty(), "empty removes");
}

/// Every editable row writes a value its type accepts; a bool is only one of its spellings; a
/// body (markdown, a text) is not a one-line row.
#[test]
fn edits_are_well_typed() {
    use osis::core::BODY;
    let d = crate::common::data();
    let e = osis_kit::facets::create(&d, "event").unwrap();
    osis_app::facets::event_time::set_repeat(&d, e, Some(osis_app::event::RepeatFreq::Weekly)).unwrap();
    let s = osis_kit::text_session::TextSession::open(osis(&d), osis_kit::testing::undo(&d), e, d.registry.key(BODY.name().as_str()).unwrap(), osis::p![], |_| ()).unwrap();
    s.edit("", "line one\nline two\n");
    s.commit().unwrap();
    drop(s);
    let rows = d.field_rows(e).unwrap();
    for r in rows.iter().filter(|r| r.edit != Edit::None) {
        let text = match r.edit {
            Edit::Int => "3",
            Edit::Float => "1.5",
            Edit::Bool => "true",
            Edit::Case => "monthly",
            _ => "x",
        };
        if r.ak == "body.0" {
            continue;
        }
        let res = d.set_field(e, r, text);
        if r.edit != Edit::Case || r.label == "freq" {
            res.unwrap_or_else(|err| panic!("{r:?}: {err}"));
        }
    }
    let body = rows.iter().find(|r| r.ak == "body.0").unwrap();
    assert_eq!(body.edit, Edit::None, "a text is edited in its session");
    let b = rows.iter().find(|r| r.edit == Edit::Bool);
    if let Some(b) = b {
        assert!(d.set_field(e, b, "maybe").is_err());
    }
}

/// A contact's tile reads its emails for its subtitle: one that cannot be read is told there, not shown as no email, and the
/// person is listed by their name all the same.
#[test]
fn a_tile_tells_of_emails_it_cannot_read() {
    let mut cfg = osis::internals::Opening::memory();
    cfg.read_limit = 1000;
    let d = osis_app::store::data(crate::common::created(cfg)).unwrap();
    let c = osis_kit::facets::create(&d, "person").unwrap();
    let many = (0..100).map(|i| (format!("someone{i}@example.org"), osis_app::contact::Labeled { label: String::new(), pref: false })).collect();
    let mut w = d.write();
    w.at(c, osis_app::contact::EMAILS).set(&many).unwrap();
    w.at(c, osis::core::NAME).set(&"Mara".to_string()).unwrap();
    w.commit().unwrap();
    let w = osis_kit::view::WindowState::default();
    let s = osis_kit::testing::cx(&d, &w, false).summary(c).unwrap();
    assert_eq!((s.name.as_str(), s.sub.contains("too large")), ("Mara", true), "{s:?}");
}

/// A value that cannot be read shows as such, read-only: an empty editable row could overwrite it.
#[test]
fn a_value_too_large_to_read_is_no_empty_row() {
    let mut cfg = osis::internals::Opening::memory();
    cfg.read_limit = 1000;
    let d = osis_app::store::data(crate::common::created(cfg)).unwrap();
    let n = osis_kit::facets::create(&d, "note").unwrap();
    let mut w = d.write();
    w.at(n, osis::core::BODY).set(&"x".repeat(2000)).unwrap();
    w.commit().unwrap();
    let rows = d.field_rows(n).unwrap();
    let row = rows.iter().find(|r| r.ak == "body.0").unwrap();
    assert_eq!(row.edit, Edit::None, "{row:?}");
    assert!(row.value.contains("too large"), "{row:?}");
}
