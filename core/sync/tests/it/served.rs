//! What of an entry's kind decides whom it reaches (spec/sync-opens.md, Properties; spec/sync-store.md §3).

use crate::harness::bent::{hold, make};
use crate::harness::{RULE_CAP, World, grant};
use crate::hostile::gives;
use osis_base::{Actor, Role};
use osis_schema::core_types::Grant;

fn nodes(n: usize) -> World {
    let mut w = World::new(0);
    w.cap = RULE_CAP * 5;
    for _ in 0..n {
        w.add_node();
    }
    w.run();
    for (i, j) in (0..n).flat_map(|i| (0..n).map(move |j| (i, j))).filter(|(i, j)| i != j) {
        w.discover(i, j);
    }
    w.run();
    w
}

/// Key actors, so many that a role commit granting them all has its part in pages.
fn many() -> Vec<(Actor, Option<Grant>)> {
    let keys = (0..60).map(|n| osis_crypto::KeyActor::from_seed(&osis_crypto::Secret32::from_bytes([n; 32])).keys().clone());
    keys.map(|k| (Actor::Key(k.id()), Some(Grant { keys: Some(k), ..grant(Role::Sync) }))).collect()
}

// spec/sync-store.md §3 Taken on their own signature, spec/sync-opens.md §4 Wanted: the pages of a role commit come with it,
// on the thing itself or on an actor held by its permissions unit alone, whether made before node 1 came to want the
// thing or after.
#[test]
fn a_role_commit_in_pages_reaches_who_judges_by_it() {
    for (inside, before) in [(false, true), (false, false), (true, true), (true, false)] {
        let mut w = nodes(2);
        let (t, m) = (make(&mut w, 0, false), make(&mut w, 0, true));
        w.run();
        let on = if inside { m } else { t };
        let signs = |w: &mut World| w.write(0, |e| e.sign_role(&on, false, &many(), &[])).unwrap().unwrap();
        let early = before.then(|| signs(&mut w));
        w.grants(0, t, m, &grant(Role::Read)).unwrap();
        gives(&mut w, 0, t, 1, Role::Read);
        w.run();
        hold(&mut w, 1, t);
        w.run();
        let c = early.unwrap_or_else(|| signs(&mut w));
        w.run();
        assert!(!w.engine(1).closure_holds(&m));
        assert!(w.engine(1).holds_commit(&c) && w.engine(1).closure_holds(&t), "inside {inside}, before {before}");
    }
}

// The pages of a wanted thing's role commit are named by no stream: whatever they are lost with, the next connection
// brings them.
#[test]
fn pages_lost_with_a_connection_are_asked_for_again() {
    for after in 0..6 {
        let mut w = nodes(2);
        let t = make(&mut w, 0, false);
        w.run();
        let c = w.write(0, |e| e.sign_role(&t, false, &many(), &[])).unwrap().unwrap();
        gives(&mut w, 0, t, 1, Role::Read);
        hold(&mut w, 1, t);
        while !w.engine(1).pends(&c) {
            assert!(w.step_or_wake());
        }
        (0..after).for_each(|_| assert!(w.step_or_wake()));
        w.sever(0, 1);
        w.flush();
        w.rejoin(0, 1);
        w.run();
        assert!(w.engine(1).holds_commit(&c) && w.engine(1).closure_holds(&t), "cut {after} steps after the commit came");
    }
}

// spec/sync-opens.md §6 Telling: who was removed by a role commit in pages is told, pages and all, as no unit of the thing
// is served it any more.
#[test]
fn a_removal_in_pages_is_told() {
    let mut w = nodes(2);
    w.expect_lost(1);
    let t = make(&mut w, 0, false);
    gives(&mut w, 0, t, 1, Role::Read);
    w.run();
    hold(&mut w, 1, t);
    w.run();
    let bob = Actor::Thing(w.node(1).account.unwrap());
    w.partition(0, 1);
    let ends: Vec<_> = std::iter::once((bob, None)).chain(many()).collect();
    w.write(0, |e| e.sign_role(&t, true, &ends, &[])).unwrap().unwrap();
    w.run();
    w.rejoin(0, 1);
    w.run();
    assert!(!w.engine(0).roster(&t).contains_key(&bob));
    assert!(!w.engine(1).closure_holds(&t), "Bob knows, and lets it go");
}
