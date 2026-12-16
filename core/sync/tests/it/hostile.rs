//! What a hostile party gets of an honest node (spec/sync-opens.md, Properties). It plays by the same engine, told
//! what it lies about.

use crate::harness::{World, contacts, grant};
use osis_base::{Ak, Role, Tid, Value};
use osis_crdt::{Op, PathOp};
use osis_engine::Mutation;
use osis_engine::flows::Lowering;
use osis_schema::core_types as ct;

/// A thing node `i` mints with its account as admin and holds, an actor or not.
fn make(w: &mut World, i: usize, actor: bool) -> Tid {
    let d = w.node(i).account.unwrap();
    w.write(i, |e| {
        let mut m = Mutation::new();
        let t = if actor { e.new_actor_in(&mut m, d) } else { e.new_thing(&mut m, d) };
        m.set(t, &Ak::new("x:v.0").unwrap(), &Value::Str("v".into())).unwrap();
        m.op(d, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t)) }).unwrap();
        e.commit(m).unwrap();
        t
    })
}

fn hold(w: &mut World, i: usize, t: Tid) {
    let d = w.node(i).account.unwrap();
    w.write(i, |e| {
        let mut m = Mutation::new();
        m.op(d, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t)) }).unwrap();
        e.commit(m).unwrap();
    });
}

// spec/sync-judgement.md §2 Logs: whoever administers a thing another holds learns nothing of the other's actors by
// granting them roles there, also where it says it has their logs. Bob (node 1) was shown once that Alice's M is an
// actor, and no more; Alice holds his U.
#[test]
#[ignore = "issues/log-served-by-a-peers-word.md"]
fn a_grant_on_a_trap_thing_brings_no_log() {
    let mut w = contacts();
    let (m, u) = (make(&mut w, 0, true), make(&mut w, 1, false));
    let alice = w.node(0).account.unwrap();
    w.told(1, u, alice, &grant(Role::Read)).unwrap();
    w.run();
    hold(&mut w, 0, u);
    w.run();
    w.grants(1, u, m, &grant(Role::Sync)).unwrap();
    w.run();
    let ends = |w: &mut World| {
        let x = make(w, 0, true);
        let on = w.write(0, |e| e.grant(&m, x, &grant(Role::Write))).unwrap().commits;
        let off = w.write(0, |e| e.lower(&m, &Lowering { actor: x.into(), new: None, retain: None })).unwrap().commits;
        w.run();
        on.into_iter().chain(off).filter(|c| w.engine(1).header(c).is_some()).count()
    };
    assert_eq!(ends(&mut w), 0, "by the grant");
    w.write(1, |e| e.log_named(m, u)).unwrap();
    w.run();
    assert!(w.engine(1).log_for(&m).contains(&u), "it says so");
    assert_eq!(ends(&mut w), 0, "by its word");
}
