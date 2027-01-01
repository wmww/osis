//! The actions layer across two nodes of one account (commits delivered by hand, the engine-level
//! path of core's tests) and over malformed synced data.
use osis_kit::testing::osis;
use osis::internals::Internals as _;
use osis::core::{BODY};
use osis::{Tid, Value};
use osis::internals::{ManualClock};
use osis_kit::store::Data;
use std::sync::Arc;
use crate::common::{cfg, deliver};
use crate::data::found;

/// Two nodes of one account, paired; nothing synced yet beyond the pairing.
fn two() -> (Data, Data) {
    let (a, b, _) = two_clocked();
    (a, b)
}

/// `two`, with the clock both read.
fn two_clocked() -> (Data, Data, Arc<ManualClock>) {
    let clock = crate::common::clock();
    // pairing reaches the account over a connection; everything after is delivered by hand
    let net = osis::internals::ManualNet::new(clock.clone());
    let on = |seed| {
        let mut o = cfg(seed, &clock);
        o.knobs.net = Some(net.clone());
        o
    };
    let a = crate::common::created(on(1));
    a.listen(&["peer://127.0.0.1:1"]).unwrap();
    let acc = osis_account::Account::of(&a).unwrap().unwrap();
    let offering = acc.offer_pairing(&a).unwrap();
    let o = on(2);
    let j = osis_account::pair(osis::internals::create(o).unwrap(), offering.offer()).unwrap();
    let request = j.request().clone();
    let b = {
        let (mut accept, mut finish) = (std::pin::pin!(offering.accept(&request)), std::pin::pin!(j.finish()));
        let (mut granted, mut b) = (false, None);
        for _ in 0..20 {
            if granted && b.is_some() {
                break;
            }
            let cx = &mut std::task::Context::from_waker(std::task::Waker::noop());
            if !granted && let std::task::Poll::Ready(r) = accept.as_mut().poll(cx) {
                granted = r.map(|_| true).unwrap();
            }
            if b.is_none() && let std::task::Poll::Ready(r) = finish.as_mut().poll(cx) {
                b = Some(r.unwrap().0);
            }
            net.run();
        }
        b.unwrap()
    };
    // the pairing's connection ends: a pass over a peer nobody runs would never end
    net.set_online(0, false);
    net.run();
    (osis_app::store::data(a).unwrap(), osis_app::store::data(b).unwrap(), clock)
}

fn sync(a: &Data, b: &Data) {
    deliver(osis(a), osis(b));
    deliver(osis(b), osis(a));
}

fn views_in(d: &Data, v: &[Tid]) -> Vec<String> {
    v.iter().filter(|t| d.is_scope(**t).unwrap()).map(|t| d.name(*t).unwrap()).collect()
}

/// A node paired a moment ago writes home before it holds any of it: it seeds nothing, and once
/// synced both nodes show the account's views once each and its favorite, which either may
/// remove or move.
#[test]
fn a_paired_node_writes_home_before_it_syncs() {
    let (a, b) = two();
    assert_eq!(a.home().unwrap(), b.home().unwrap(), "home is the account");
    let n = b.create_note().unwrap();
    b.toggle_favorite(n).unwrap();
    sync(&a, &b);
    for d in [&a, &b] {
        assert_eq!(d.collections().unwrap().len(), 4);
        let favs = d.favorites().unwrap();
        assert_eq!(views_in(d, &favs), vec!["Calendar", "People", "Tags", "Recent"], "views once each: {favs:?}");
        assert!(favs.contains(&n));
        assert_eq!(found(d, "calendar").scopes.len(), 1, "one Calendar scope");
    }
    // everything the app shows is held from home, so it syncs to every node of the account
    assert_eq!(a.things().unwrap(), b.things().unwrap());
    a.toggle_favorite(n).unwrap();
    assert!(!a.is_favorite(n).unwrap());
    sync(&a, &b);
    assert!(!b.is_favorite(n).unwrap());
    let len = a.favorites().unwrap().len();
    crate::common::drag(&a, 0, len - 1).unwrap();
    sync(&a, &b);
    assert_eq!(a.favorites().unwrap(), b.favorites().unwrap());
    assert_eq!(a.favorites().unwrap().len(), len);
}

/// Concurrent reorders and a concurrent delete merge into one list without duplicates or gone
/// things.
#[test]
fn concurrent_reorder_and_delete() {
    let (a, b) = two();
    let ns: Vec<Tid> = (0..3).map(|_| a.create_note().unwrap()).collect();
    for n in &ns {
        a.toggle_favorite(*n).unwrap();
    }
    sync(&a, &b);
    let len = a.favorites().unwrap().len();
    assert_eq!(b.favorites().unwrap().len(), len);
    // both move the same favorite to different ends; b deletes another
    crate::common::drag(&a, len - 1, 0).unwrap();
    crate::common::drag(&b, len - 1, 2).unwrap();
    b.delete(ns[0]).unwrap();
    a.toggle_favorite(ns[1]).unwrap();
    sync(&a, &b);
    let fa = a.favorites().unwrap();
    assert_eq!(fa, b.favorites().unwrap());
    let mut dedup = fa.clone();
    dedup.sort();
    dedup.dedup();
    assert_eq!(dedup.len(), fa.len(), "no duplicates: {fa:?}");
    assert!(!fa.contains(&ns[0]) && !fa.contains(&ns[1]));
    assert!(fa.contains(&ns[2]));
    assert_eq!(fa.len(), len - 2);
}

/// The open thing of a node paired a moment ago stays open when the account's home arrives.
#[test]
fn open_survives_the_home_arriving() {
    let (a, b) = two();
    let n = b.create_note().unwrap();
    assert_eq!(b.opened().unwrap(), Some(n));
    sync(&a, &b);
    assert_eq!(b.opened().unwrap(), Some(n), "still open once synced");
    b.set_open(None).unwrap();
    assert_eq!(b.opened().unwrap(), None);
}

/// Demo data once per account: a second node sees it and adds none; existing favorites stay.
#[test]
fn demo_once_per_account() {
    let (a, b) = two();
    let n = a.create_note().unwrap();
    a.toggle_favorite(n).unwrap();
    assert!(osis_app::demo::add(&a).unwrap());
    assert!(a.is_favorite(n).unwrap(), "demo keeps the account's favorites");
    sync(&a, &b);
    assert!(!osis_app::demo::add(&b).unwrap());
    let count = |d: &Data| d.things().unwrap().iter().copied().filter(|t| d.name(*t).unwrap() == "Home").count();
    assert_eq!(count(&b), 1);
}

/// A deleted tag leaves no ghost behind (every strong to it goes too).
#[test]
fn deleted_tag_is_gone() {
    let (a, _) = two();
    osis_app::demo::add(&a).unwrap();
    let by_name = |n: &str| a.things().unwrap().iter().copied().find(|t| a.name(*t).unwrap() == n).unwrap();
    let garden = by_name("Garden");
    let home_tag = by_name("Home");
    a.delete(garden).unwrap();
    assert!(!a.things().unwrap().contains(&garden), "deleted tag still listed");
    assert!(!a.tag_contents(home_tag).unwrap().0.contains(&garden));
}

/// The other node deletes the open thing: this one goes home, and the open editor's sessions,
/// dropped then, do not bring it back.
#[test]
fn remote_delete_of_the_open_thing() {
    let (a, b) = two();
    let n = a.create_note().unwrap();
    let s = osis_kit::text_session::TextSession::open(osis(&a), osis_kit::testing::undo(&a), n, a.registry.key(BODY.name().as_str()).unwrap(), osis::p![], |_| ()).unwrap();
    s.edit("", "hello");
    s.commit().unwrap();
    sync(&a, &b);
    b.delete(n).unwrap();
    sync(&a, &b);
    assert_eq!(a.opened().unwrap(), None, "a deleted thing is not open");
    assert!(!a.things().unwrap().contains(&n));
    drop(s);
    assert_eq!(a.db.at(n, BODY).get().unwrap(), None, "no resurrection");
}

// promise: app-engages-any-state
/// A synced thing may hold anything: wrong types, unknown enum cases. Every read the screens
/// make treats such an aspect as absent instead of failing the whole screen.
/// (Not core aspects: a commit whose value does not fit a core type is malformed.)
#[test]
fn malformed_aspects_do_not_break_reads() {
    let (a, _) = two();
    osis_app::demo::add(&a).unwrap();
    let home = a.home().unwrap();
    let bad = |w: &mut osis_kit::store::Write<'_>, ak: &str, v: Value| -> osis::Result<()> {
        let t = w.create(a.me().unwrap(), None)?;
        w.at(home, osis::core::HOLDS).add(&osis::Strong(t))?;
        w.at(t, osis::internals::untyped(ak)).set(&v)?;
        Ok(())
    };
    let mut w = a.write();
    bad(&mut w, "ui:collection.0", Value::Enum(9, None)).unwrap();
    bad(&mut w, "osis_app:color.0", Value::Int(1)).unwrap();
    bad(&mut w, "event:start.0", Value::Str("tomorrow".into())).unwrap();
    bad(&mut w, "event:start.0", Value::Enum(1, Some(Box::new(Value::Int(i64::MAX))))).unwrap();
    bad(&mut w, "event:end.0", Value::Enum(2, Some(Box::new(Value::Int(i64::MAX))))).unwrap();
    bad(&mut w, "contact:org.0", Value::Str("Acme".into())).unwrap();
    bad(&mut w, "contact:emails.0", Value::List(vec![])).unwrap();
    w.commit().unwrap();
    // an event with a far start and a huge duration
    {
        let mut w = a.write();
        let t = w.create(a.me().unwrap(), None).unwrap();
        w.at(home, osis::core::HOLDS).add(&osis::Strong(t)).unwrap();
        w.at(t, osis_app::event::START).set(&osis_app::event::Start::At(osis_app::event::Wall { time: i64::MAX - 1, zone: None })).unwrap();
        w.at(t, osis_app::event::END).set(&osis_app::event::End::After(i64::MAX)).unwrap();
        w.commit().unwrap();
    }
    let things = a.things().unwrap();
    assert!(things.len() > 40);
    for t in things.iter() {
        let w = osis_kit::view::WindowState::default();
        let cx = osis_kit::testing::cx(&a, &w, false);
        cx.summary(*t).unwrap();
        osis_kit::view::source::main_color(&cx, *t).unwrap();
        osis_kit::views::page(&cx, *t).unwrap();
    }
    a.favorites().unwrap();
    a.collections().unwrap();
    for q in ["a", "acme", "tomorrow", "7"] {
        found(&a, q);
    }
    assert!(!a.holds(home).unwrap().is_empty());
}

/// Concurrent favorites, before the first sync and after: both nodes settle on one list.
#[test]
fn concurrent_favorites_converge() {
    let (a, b) = two();
    let na = a.create_note().unwrap();
    let nb = b.create_note().unwrap();
    a.toggle_favorite(na).unwrap();
    b.toggle_favorite(nb).unwrap();
    sync(&a, &b);
    let ma = a.create_note().unwrap();
    let mb = b.create_note().unwrap();
    a.toggle_favorite(ma).unwrap();
    b.toggle_favorite(mb).unwrap();
    sync(&a, &b);
    let f = a.favorites().unwrap();
    assert_eq!(f, b.favorites().unwrap());
    for t in [na, nb, ma, mb] {
        assert!(f.contains(&t), "{f:?}");
    }
    // no writes from reads: another sync round changes nothing
    let before = osis(&a).engine(|e| e.commit_ids().len());
    let _ = (a.favorites().unwrap(), b.favorites().unwrap(), a.opened().unwrap(), b.opened().unwrap());
    sync(&a, &b);
    assert_eq!(osis(&a).engine(|e| e.commit_ids().len()), before);
}

/// One node unfavorites a thing the other favorited while the other favorites something else.
#[test]
fn unfavorite_survives_a_concurrent_favorite() {
    let (a, b) = two();
    let (small, big) = (&a, &b);
    let n = big.create_note().unwrap();
    big.toggle_favorite(n).unwrap();
    sync(&a, &b);
    let m = small.create_note().unwrap();
    sync(&a, &b);
    small.toggle_favorite(n).unwrap();
    big.toggle_favorite(m).unwrap();
    sync(&a, &b);
    let f = a.favorites().unwrap();
    assert_eq!(f, b.favorites().unwrap());
    assert!(f.contains(&m));
    assert!(!f.contains(&n), "unfavorite lost: {f:?}");
}

/// The look across two nodes and over malformed synced values: both read one choice, a value of
/// another shape or an unknown mode reads as unset, an unknown theme id is only a string (the UI
/// falls back to the default theme).
#[test]
fn look_merges_and_tolerates_odd_values() {
    use osis_kit::schema::Mode;
    let (a, b) = two();
    a.set_theme("velocity").unwrap();
    b.set_theme("slate").unwrap();
    b.set_mode(Mode::Dark).unwrap();
    sync(&a, &b);
    assert_eq!(a.look().unwrap(), b.look().unwrap());
    assert_eq!(a.look().unwrap().1, Mode::Dark);
    let home = a.home().unwrap();
    let mut w = a.write();
    w.at(home, osis::internals::untyped("ui:theme.0")).set(&Value::Int(3)).unwrap();
    w.at(home, osis::internals::untyped("ui:mode.0")).set(&Value::Enum(7, None)).unwrap();
    w.commit().unwrap();
    assert_eq!(a.look().unwrap(), (None, Mode::Auto), "odd values read as unset");
    a.set_theme("no-such-theme").unwrap();
    assert_eq!(a.look().unwrap().0.as_deref(), Some("no-such-theme"));
}

/// Reordering is a sequence move: a favorite one node moves while the other removes it stays
/// removed, and both nodes end with the same order.
#[test]
fn reorder_against_concurrent_unfavorite() {
    let (a, b) = two();
    let n1 = a.create_note().unwrap();
    let n2 = a.create_note().unwrap();
    a.toggle_favorite(n1).unwrap();
    a.toggle_favorite(n2).unwrap();
    sync(&a, &b);
    let favs = a.favorites().unwrap();
    assert_eq!(b.favorites().unwrap(), favs);
    let i = favs.iter().position(|t| *t == n2).unwrap();
    crate::common::drag(&a, i, 0).unwrap();
    assert_eq!(a.favorites().unwrap()[0], n2);
    b.toggle_favorite(n2).unwrap();
    sync(&a, &b);
    assert!(!a.favorites().unwrap().contains(&n2), "the removal wins over the move");
    assert_eq!(a.favorites().unwrap(), b.favorites().unwrap());
    // concurrent moves of different entries converge
    let f = a.favorites().unwrap();
    crate::common::drag(&a, f.len() - 1, 0).unwrap();
    crate::common::drag(&b, 0, 1).unwrap();
    sync(&a, &b);
    assert_eq!(a.favorites().unwrap(), b.favorites().unwrap());
    assert_eq!(a.favorites().unwrap().len(), f.len());
}

/// Two nodes fill in different fields of a contact's absent org (and names) at once: both
/// fields survive, whichever node writes later (a whole-struct write with defaults would
/// overwrite the other's field with an empty one).
#[test]
fn contact_fields_of_an_absent_struct_race() {
    use osis_app::contact::{NAMES, ORG};
    use crate::common::save;
    use osis_app::facets::contact::contact_form;
    for later_is_b in [false, true] {
        let (a, b, clock) = two_clocked();
            let c = osis_kit::facets::create(&a, "person").unwrap();
        let mut w = a.write();
        w.at(c, NAMES).remove().unwrap();
        w.commit().unwrap();
        sync(&a, &b);
        let row = |d: &Data, label: &str| contact_form(d, c).unwrap().into_iter().find(|r| r.label == label).unwrap();
        let (first, second) = if later_is_b { (&a, &b) } else { (&b, &a) };
        save(first, &row(first, "Title"), "Gardener").unwrap();
        save(first, &row(first, "Given name"), "Theo").unwrap();
        clock.advance(1000);
        save(second, &row(second, "Organisation"), "Acme").unwrap();
        save(second, &row(second, "Family name"), "Lind").unwrap();
        sync(&a, &b);
        for d in [&a, &b] {
            let org = d.db.at(c, ORG).get().unwrap().unwrap();
            assert_eq!((org.title.as_str(), org.name.as_str()), ("Gardener", "Acme"));
            let n = d.db.at(c, NAMES).get().unwrap().unwrap();
            assert_eq!((n.given.as_deref(), n.family.as_deref()), (Some("Theo"), Some("Lind")));
        }
    }
}

/// Renaming an email on one node while the other relabels it: one entry under the new
/// address. (The relabel is a field write into the renamed-away entry, which stays removed:
/// removal is final, notes/crdt.md What the rule fixes.)
#[test]
fn email_rename_against_concurrent_edits() {
    use osis_app::contact::EMAILS;
    use crate::common::save;
    use osis_app::facets::contact::contact_form;
    let (a, b, clock) = two_clocked();
    let c = osis_kit::facets::create(&a, "person").unwrap();
    let add = |d: &Data| contact_form(d, c).unwrap().into_iter().find(|r| r.placeholder == "Add an email").unwrap();
    let email = |d: &Data, v: &str| contact_form(d, c).unwrap().into_iter().find(|r| r.value == v).unwrap();
    save(&a, &add(&a), "x@a.org").unwrap();
    sync(&a, &b);
    // both rename the same address: both new ones stay (no data lost)
    save(&a, &email(&a, "x@a.org"), "y@a.org").unwrap();
    clock.advance(10);
    save(&b, &email(&b, "x@a.org"), "z@a.org").unwrap();
    sync(&a, &b);
    let keys = |d: &Data| d.db.at(c, EMAILS).get().unwrap().unwrap_or_default().into_keys().collect::<Vec<_>>();
    assert_eq!(keys(&a), keys(&b));
    assert_eq!(keys(&a), vec!["y@a.org".to_string(), "z@a.org".to_string()]);
    // a stale row (its address removed elsewhere meanwhile) saved: the new address is added
    let stale = email(&a, "y@a.org");
    save(&b, &email(&b, "y@a.org"), "").unwrap();
    sync(&a, &b);
    save(&a, &stale, "w@a.org").unwrap();
    sync(&a, &b);
    assert_eq!(keys(&b), vec!["w@a.org".to_string(), "z@a.org".to_string()]);
}

/// An "All fields" edit of one field and a nudge of the same aspect on the other node: both
/// survive (the nudge's whole-value write diffs against what it read).
#[test]
fn field_edit_and_nudge_merge() {
    use osis_app::event::{START, Start};
    let (a, b, clock) = two_clocked();
    let e = osis_kit::facets::create(&a, "event").unwrap();
    sync(&a, &b);
    let Some(Start::At(w0)) = a.db.at(e, START).get().unwrap() else { panic!() };
    let rows = a.field_rows(e).unwrap();
    let zone = rows.iter().find(|r| r.ak == "event:start.0" && r.label == "zone").unwrap().clone();
    a.set_field(e, &zone, "Europe/Berlin").unwrap();
    clock.advance(10);
    osis_app::facets::event_time::nudge(&b, e, osis_app::time::HOUR, 0).unwrap();
    sync(&a, &b);
    for d in [&a, &b] {
        let Some(Start::At(w)) = d.db.at(e, START).get().unwrap() else { panic!() };
        assert_eq!((w.time, w.zone.as_deref()), (w0.time + osis_app::time::HOUR, Some("Europe/Berlin")));
    }
}

/// Adversarial favorites interleavings: concurrent moves of one entry, a move against a
/// remove-and-re-add, moves onto entries the other node added. Both nodes end with one order,
/// without duplicates, and a removal is never undone by a move.
#[test]
fn favorites_moves_adversarial() {
    for round in 0..4 {
        let (a, b, clock) = two_clocked();
        // entries each node added before the first sync
        let na: Vec<Tid> = (0..3).map(|_| a.create_note().unwrap()).collect();
        let nb: Vec<Tid> = (0..3).map(|_| b.create_note().unwrap()).collect();
        for n in &na {
            a.toggle_favorite(*n).unwrap();
        }
        for n in &nb {
            b.toggle_favorite(*n).unwrap();
        }
        sync(&a, &b);
        let f = a.favorites().unwrap();
        assert_eq!(f, b.favorites().unwrap());
        let len = f.len();
        let pos = |d: &Data, t: Tid| d.favorites().unwrap().iter().position(|x| *x == t).unwrap();
        match round {
            0 => {
                // the same entry moved both ways at once
                crate::common::drag(&a, pos(&a, nb[0]), 0).unwrap();
                clock.advance(5);
                crate::common::drag(&b, pos(&b, nb[0]), len - 1).unwrap();
            }
            1 => {
                // a moves while b removes then re-adds it (the re-add is a new entry at the end)
                crate::common::drag(&a, pos(&a, na[2]), 0).unwrap();
                b.toggle_favorite(na[2]).unwrap();
                b.toggle_favorite(na[2]).unwrap();
            }
            2 => {
                // every entry dragged to the front on one side, the back on the other
                for t in na.iter().chain(&nb) {
                    crate::common::drag(&a, pos(&a, *t), 0).unwrap();
                    crate::common::drag(&b, pos(&b, *t), len - 1).unwrap();
                    clock.advance(1);
                }
            }
            _ => {
                // b removes an entry a moves past, and a removes one b moves onto
                crate::common::drag(&a, pos(&a, na[0]), len - 1).unwrap();
                b.toggle_favorite(na[1]).unwrap();
                crate::common::drag(&b, pos(&b, nb[2]), pos(&b, na[2])).unwrap();
                a.toggle_favorite(na[2]).unwrap();
            }
        }
        sync(&a, &b);
        let fa = a.favorites().unwrap();
        assert_eq!(fa, b.favorites().unwrap(), "round {round}");
        let mut dedup = fa.clone();
        dedup.sort();
        dedup.dedup();
        assert_eq!(dedup.len(), fa.len(), "round {round}: duplicates {fa:?}");
        match round {
            1 => assert!(fa.contains(&na[2]), "re-added"),
            3 => assert!(!fa.contains(&na[1]) && !fa.contains(&na[2]), "removals win"),
            _ => assert_eq!(fa.len(), len, "round {round}"),
        }
        // the moved order is reachable: moving an entry to the very front puts it there
        let own = na[0];
        if fa.contains(&own) {
            crate::common::drag(&a, pos(&a, own), 0).unwrap();
            assert_eq!(a.favorites().unwrap()[0], own, "round {round}");
        }
    }
}

/// A form saved on focus loss after its thing was deleted (here, or concurrently on the other
/// node) must not bring the thing back into the app.
#[test]
fn form_save_after_a_delete() {
    use crate::common::save;
    use osis_app::facets::contact::contact_form;
    let (a, b) = two();
    let c = osis_kit::facets::create(&a, "person").unwrap();
    sync(&a, &b);
    let title = |d: &Data, c| contact_form(d, c).unwrap().into_iter().find(|r| r.label == "Title").unwrap();
    let on_a = title(&a, c);
    // deleted elsewhere, saved here before hearing of it
    b.delete(c).unwrap();
    let _ = save(&a, &on_a, "Gardener");
    sync(&a, &b);
    for d in [&a, &b] {
        assert!(!d.things().unwrap().contains(&c), "a concurrent field write does not revive it");
    }
    // deleted here, the stale form saved afterwards
    let c2 = osis_kit::facets::create(&a, "person").unwrap();
    let on = title(&a, c2);
    a.delete(c2).unwrap();
    let _ = save(&a, &on, "Gardener");
    assert!(!a.things().unwrap().contains(&c2));
    assert!(a.opened().unwrap().is_none());
}

/// A window is per node: a state write on one node's window does not touch another's open thing.
#[test]
fn windows_do_not_interfere() {
    use osis_kit::schema::WEEK;
    use osis_kit::view::{Act, WindowState};
    let (a, b) = two();
    sync(&a, &b);
    let n = a.create_note().unwrap();
    let m = b.create_note().unwrap();
    sync(&a, &b);
    assert_eq!((a.opened().unwrap(), b.opened().unwrap()), (Some(n), Some(m)), "each window keeps its own");
    let (wa, wb) = (WindowState::default(), WindowState::default());
    Act::new(&a, &wa).set_state(WEEK, "cal", &3).unwrap();
    Act::new(&b, &wb).set_state(WEEK, "cal", &-1).unwrap();
    sync(&a, &b);
    let (ca, cb) = (osis_kit::testing::cx(&a, &wa, false), osis_kit::testing::cx(&b, &wb, false));
    assert_eq!(ca.state(WEEK, "cal").unwrap(), Some(3));
    assert_eq!(cb.state(WEEK, "cal").unwrap(), Some(-1));
    assert_eq!((a.opened().unwrap(), b.opened().unwrap()), (Some(n), Some(m)));
    assert_ne!(a.window().unwrap(), b.window().unwrap());
}
