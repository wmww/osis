//! Nodes at rest (spec/sync.md §2 Work in proportion to change): a change of each kind ends, and what it leaves at a
//! node is at rest too: opened again, the node asks its peers about what an idle one does. One that asks without end
//! fails the run it is in (`World::cap`). What a change costs by the things shared: `rotation`, `idle`.

use crate::harness::Step::*;
use crate::harness::history::{Gives, Holder, world_of};
use crate::harness::{World, fixture, grant, play};
use osis_base::{Actor, Role, Tid};
use osis_engine::flows::Lowering;
use osis_schema::core_types::NotificationKind;

/// Admins 0 and 1, reader 2 and node 3, which keeps in a blind store: things 0 and 1 so shared, thing 0 an
/// actor in a ring with thing 2, each reading the other. Quiet.
fn sharing() -> World {
    fixture("rest", || {
        let mut w = world_of(0, 4, 4);
        osis_base::memo::check_effects(false);
        w.cap = crate::harness::WIDE_CAP;
        w.expect(|_, k| matches!(k, NotificationKind::Fork(_)));
        let things = (0..2).flat_map(|k| [New(0), Grant(0, k, 1, Gives::Writes), Grant(0, k, 2, Gives::Reads), Grant(0, k, 3, Gives::Syncs)]);
        play(&mut w, &things.chain([Run]).collect::<Vec<_>>());
        for k in 0..2 {
            let (t, b) = (thing(&w, k), account(&w, 1));
            w.write(0, |e| e.grant(&t, b, &grant(Role::Admin))).unwrap();
        }
        play(&mut w, &[New(0), Rotate(0, 0), Rotate(0, 2), Give(0, 0, Holder::Thing(2), Gives::Reads), Give(0, 2, Holder::Thing(0), Gives::Reads), Run]);
        // the first connection after first contact proves more than a later one
        opened_again(&mut w);
        w.cap = crate::harness::RULE_CAP;
        w
    })
}

fn thing(w: &World, k: usize) -> Tid {
    w.history.things[k].0
}

fn account(w: &World, i: usize) -> Tid {
    w.node(i).account.unwrap()
}

/// Admins 0 and 1 of thing 1 remove each other apart, node 2 down: it comes to hold both removals at once, so it is
/// on no side, and keeps what it read.
fn fork(w: &mut World) {
    let t = thing(w, 1);
    w.power_off(2);
    w.partition(0, 1);
    for (i, j) in [(0, 1), (1, 0)] {
        let other = Actor::Thing(account(w, j));
        w.write(i, |e| e.lower(&t, &Lowering { actor: other, new: None, retain: None })).unwrap();
    }
    w.flush();
    play(w, &[Heal, Run]);
    w.power_on(2);
    w.run();
    assert!(w.engine(2).pending_on_a_fork(&t), "node 2 is on no side");
}

/// Node 2 is removed from thing 0: that and the thing beside it in the ring rotate.
fn removal(w: &mut World) {
    let keys = |w: &mut World| [0, 2].map(|k| { let t = thing(w, k); w.engine(0).current_keys(&t) });
    let before = keys(w);
    play(w, &[Remove(0, 0, Holder::Node(2)), Run]);
    let after = keys(w);
    assert!((0..2).all(|i| before[i].is_disjoint(&after[i])), "both rotated");
}

/// Node 2 stops and opens again: the deliveries until all is quiet.
fn opened_again(w: &mut World) -> u64 {
    let d = w.deliveries;
    w.power_off(2);
    w.power_on(2);
    w.run();
    w.deliveries - d
}

type Change = (&'static str, fn(&mut World));

/// Each made on what those before it left.
const CHANGES: &[Change] = &[
    ("an edit", |w| play(w, &[Write(0, 0), Run])),
    ("a grant", |w| play(w, &[Give(0, 0, Holder::Node(3), Gives::Reads), Run])),
    ("a removal in a ring", removal),
    ("a fork", fork),
];

// promise: work-proportional
#[test]
fn a_change_ends_and_leaves_a_node_at_rest() {
    let mut w = sharing();
    let idle = opened_again(&mut w);
    for (name, change) in CHANGES {
        change(&mut w);
        // a peer tells what it told on the connection before once more
        let n = opened_again(&mut w);
        assert!(n <= 2 * idle, "after {name}, node 2 opened again: {n} deliveries, {idle} before any change");
    }
}
