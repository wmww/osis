//! Whole stories over several nodes, through the product's own steps (spec/sync-opens.md): what those outside an account
//! learn of it, and who gets what while others are away.

use crate::harness::*;
use osis_base::{Role, Tid, Value};
use osis_engine::flows::Lowering;

fn value(w: &mut World, i: usize, t: Tid) -> Option<String> {
    match w.engine(i).get(&t, &history::value_ak()).unwrap() {
        Some(Value::Str(x)) => Some(x.to_string()),
        _ => None,
    }
}

/// Node `i` mints a thing with its account's actor, held from home.
fn mint(w: &mut World, i: usize) -> Tid {
    let k = w.history.things.len();
    play(w, &[Step::New(i)]);
    w.history.things[k].0
}

/// Node `i` gives node `j`'s account `role` on `t` and tells it.
fn share(w: &mut World, i: usize, t: Tid, j: usize, role: Role) {
    let actor = w.node(j).account.unwrap().actor;
    w.told(i, t, actor, &grant(role)).unwrap();
}

fn revoke(w: &mut World, i: usize, t: Tid, actor: Tid) {
    w.write(i, |e| e.lower(&t, &Lowering { actor, new: None, retain: None })).unwrap();
}

/// An account of nodes 0 and 1.
fn account(w: &mut World) {
    w.add_node();
    w.run();
    w.pair(0);
    w.run();
}

// two nodes of one account share its things: what one writes the other reads
#[test]
fn a_paired_node_reads_what_the_account_makes() {
    let mut w = World::new(0);
    account(&mut w);
    let t = mint(&mut w, 0);
    w.set_value(0, t, "one");
    w.run();
    assert_eq!(value(&mut w, 1, t).as_deref(), Some("one"));
    w.set_value(1, t, "two");
    w.run();
    assert_eq!(value(&mut w, 0, t).as_deref(), Some("two"));
}
