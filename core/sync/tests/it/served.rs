//! What of an entry's kind decides whom it reaches (spec/sync-opens.md, Properties; spec/sync-store.md §3).

use crate::harness::{RULE_CAP, World, fixture_with, grant, hold, make};
use crate::hostile::gives;
use osis_base::{ActorId, Role};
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

/// Actors so many that a role commit granting them all has its part in pages.
fn many() -> Vec<(ActorId, Option<Grant>)> {
    (1..=254).map(|n| (ActorId::from_bytes([n; 32]), Some(grant(Role::Sync)))).collect()
}

// spec/sync-store.md §3 Taken on their own signature, spec/sync-opens.md §4 Wanted: the pages of a role commit come with it
// to a reader, whether made before node 1 came to want the thing or after. By an actor's unit alone, and to a blind store:
// `permissions::a_role_commit_brings_its_pages_and_its_list`.
#[test]
fn a_role_commit_in_pages_reaches_who_judges_by_it() {
    for before in [true, false] {
        let mut w = nodes(2);
        let t = make(&mut w, 0);
        w.run();
        let signs = |w: &mut World| w.write(0, |e| e.sign_role(&t, None, &many(), &[])).unwrap().unwrap();
        let early = before.then(|| signs(&mut w));
        gives(&mut w, 0, t, 1, Role::Read);
        w.run();
        hold(&mut w, 1, t);
        w.run();
        let c = early.unwrap_or_else(|| signs(&mut w));
        w.run();
        assert!(w.engine(1).holds_commit(&c) && w.engine(1).closure_holds(&t), "before {before}");
    }
}

// Whatever connection the pages of a wanted thing's role commit are lost with, the next brings them.
#[test]
fn pages_lost_with_a_connection_are_asked_for_again() {
    for after in (0..).step_by(3) {
        let (mut w, (t, c)) = fixture_with("served: pages wanted", || {
            let mut w = nodes(2);
            let t = make(&mut w, 0);
            w.run();
            let c = w.write(0, |e| e.sign_role(&t, None, &many(), &[])).unwrap().unwrap();
            gives(&mut w, 0, t, 1, Role::Read);
            (w, (t, c))
        });
        hold(&mut w, 1, t);
        (0..after).for_each(|_| assert!(w.step_or_wake()));
        if w.engine(1).holds_commit(&c) {
            assert!(after > 6, "control: cut on its way");
            return;
        }
        w.sever(0, 1);
        w.flush();
        w.rejoin(0, 1);
        w.run();
        assert!(w.engine(1).holds_commit(&c) && w.engine(1).closure_holds(&t), "cut after {after} steps");
    }
}

// spec/sync-opens.md §6 Telling: who was revoked by a role commit in pages is told, pages and all, as no unit of the thing
// is served it any more.
#[test]
fn a_revoke_in_pages_is_told() {
    let mut w = nodes(2);
    w.expect_lost(1);
    let t = make(&mut w, 0);
    gives(&mut w, 0, t, 1, Role::Read);
    w.run();
    hold(&mut w, 1, t);
    w.run();
    let bob = w.node(1).account.unwrap().actor;
    w.partition(0, 1);
    let ends: Vec<_> = std::iter::once((bob, None)).chain(many()).collect();
    w.write(0, |e| e.sign_role(&t, Some(&[]), &ends, &[])).unwrap().unwrap();
    w.run();
    w.rejoin(0, 1);
    w.run();
    assert!(!w.engine(0).grants(&t).contains_key(&bob));
    assert!(!w.engine(1).closure_holds(&t), "Bob knows, and lets it go");
}
