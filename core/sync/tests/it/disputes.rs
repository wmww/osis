//! Admin disputes over real connections (spec/validity.md §5.2 Sides): what a side chosen
//! makes valid reaches the node. Beside core/engine/tests/it/disputes.rs, the other place outside
//! the API layer that names sides (tools/policy.py, the coherence rule).

use crate::harness::Step::*;
use crate::harness::history::{Gives, value_ak, world_of};
use crate::harness::{World, grant};
use osis_base::{Role, Tid, Value, Weak};
use osis_crdt::{Op, PathOp, PathSeg};
use osis_engine::Mutation;
use osis_engine::flows::Lowering;
use osis_schema::Codec;
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

/// The grant writes engine `e` trusts (spec/validity.md §5.1 Trust set), read off its disputes:
/// the harness's oracles compare nodes on one side only (`World::unreached_must_holds`).
pub(crate) fn trust_set(e: &osis_engine::Engine) -> BTreeSet<(osis_base::CommitId, u32, osis_base::Holder)> {
    e.disputes(usize::MAX).0.into_iter().filter(|d| d.side.is_some_and(|s| s.trust)).map(|d| (d.commit, d.op, d.holder)).collect()
}

// spec/validity.md §5.2 A side is an answer (what the new reading makes valid and the node lacks
// is fetched like anything newly valid), spec/sync-store.md §5 Peer budget: admins a (node 0) and
// b (node 1) of T remove each other apart; reader c (node 2) holds b's removal first, so it stands
// on b's side. a then writes a value and floods T with role commits: on b's side they give c
// nothing, so past a's node's budget c refuses them unfetched, and drops the value as invalid. c
// takes a's side: over real connections, with nothing written since, it comes to hold every one
// of them and reads the value. Fails where a choice owes no pull of what was refused (the wants
// of T's entries unmoved).
#[test]
fn switching_sides_fetches_what_the_new_side_makes_valid() {
    const BUDGET: u64 = 4_000;
    let mut w = world_of(0, 3, 3);
    w.cap = crate::harness::WIDE_CAP;
    let _ = crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Writes), Grant(0, 0, 2, Gives::Reads), Run], String::new());
    let t = w.history.things[0].0;
    let (a, b) = (w.node(0).account.unwrap(), w.node(1).account.unwrap());
    w.write(0, |e| e.grant(&t, &b, &grant(Role::Admin))).unwrap();
    let (c, n) = (w.node(2).account.unwrap(), w.engine(2).tid());
    w.write(2, |e| {
        let caps = ct::Caps { policy: [("peer_bytes".to_string(), BUDGET)].into(), things: Default::default() };
        let mut m = Mutation::new();
        m.op(c, &ct::CAPS, PathOp { path: vec![PathSeg::Key(Weak(n).to_value())], op: Op::Set(caps.to_value()) }).unwrap();
        e.commit(m).unwrap();
    });
    let _ = crate::harness::play(&mut w, &[Run, Partition(0, 1), Partition(0, 2), Run], String::new());
    w.write(1, |e| e.lower(&t, &Lowering { holder: a, new: None, retain: None })).unwrap();
    w.write(0, |e| e.lower(&t, &Lowering { holder: b, new: None, retain: None })).unwrap();
    w.run();
    let x = Value::Str("a's".into());
    w.write(0, |e| {
        let mut m = Mutation::new();
        m.set(t, &value_ak(), &x).unwrap();
        e.commit(m).unwrap()
    });
    let admin = grant(Role::Admin);
    let flood: Vec<_> = (0..12u8)
        .map(|i| {
            w.write(0, |e| {
                let mut m = Mutation::new();
                m.op(t, &ct::ROLES, PathOp { path: vec![PathSeg::Key(Value::Weak(Tid::from_bytes([i; 15])))], op: Op::Put(admin.to_value()) }).unwrap();
                e.commit(m).unwrap().expect("a role commit")
            })
        })
        .collect();
    let _ = crate::harness::play(&mut w, &[Run, Heal, Run], String::new());
    let reads = |w: &mut World, i: usize| w.engine(i).get(&t, &value_ak()).unwrap();
    let held = |w: &mut World| flood.iter().filter(|f| w.engine(2).holds_commit(f)).count();
    assert_eq!(reads(&mut w, 0), Some(x.clone()), "a reads its own write");
    let roster = w.engine(2).roster(&t);
    assert!(!roster.contains_key(&a) && roster.contains_key(&b), "c on b's side");
    assert_ne!(reads(&mut w, 2), Some(x.clone()), "a's write invalid on b's side");
    assert!(held(&mut w) < flood.len(), "c refuses a's flood past its budget: holds {}", held(&mut w));
    let (ds, _) = w.engine(2).disputes(usize::MAX);
    assert_eq!(ds.len(), 1, "{ds:?}");
    let d = &ds[0];
    // a's side: trust a's removal of b, or not b's of a
    let trust = d.holder == osis_base::Holder::from(b);
    w.write(2, |e| e.choose(d.commit, d.op, d.holder, trust)).unwrap();
    let roster = w.engine(2).roster(&t);
    assert!(roster.contains_key(&a) && !roster.contains_key(&b), "c on a's side");
    w.run();
    assert_eq!(reads(&mut w, 2), Some(x), "a's write fetched");
    assert_eq!(held(&mut w), flood.len(), "a's flood fetched");
}
