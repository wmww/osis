//! What a node refuses to write, and why: one act a row, with the error. Nothing of a refused act is written.

use crate::common::*;
use osis_base::{Actor, Role, Strong, Tid, Time, Value};
use osis_engine::flows::Lowering;
use osis_engine::peer::Peer;
use osis_engine::{Error, Mutation, Result};
use osis_schema::History;
use osis_schema::core_types::{self as ct, RetentionEntry, RetentionSetting};

/// Node 0 made `t`, which node 1 writes and node 2 reads.
struct Set {
    nodes: Vec<Peer>,
    t: Tid,
    who: [Tid; 3],
}

fn set() -> Set {
    let mut nodes = Nodes::new(3, 8).peers;
    let who = [0, 1, 2].map(|i| nodes[i].engine.tid());
    let mut m = Mutation::new();
    let t = nodes[0].engine.new_thing(&mut m, who[0]);
    nodes[0].commit(m).unwrap();
    for (i, role) in [(1, Role::Write), (2, Role::Read)] {
        nodes[0].engine.grant(&t, who[i], &grant(role)).unwrap();
        nodes[i].engine.hold(Strong(t)).unwrap();
    }
    let made = on(&mut nodes[0], &t);
    for p in &mut nodes[1..] {
        made.iter().for_each(|x| assert!(p.receive(x).is_ok()));
        p.engine.passes_in_flight(&Default::default()).unwrap();
    }
    Set { nodes, t, who }
}

fn retain(p: &mut Peer, t: Tid, e: RetentionEntry) -> Result<()> {
    let mut m = Mutation::new();
    m.set(t, &ct::RETENTION, &RetentionSetting { default: Some(e), ..Default::default() })?;
    p.commit(m).map(drop)
}

fn lower(p: &mut Peer, t: Tid, who: Tid, new: Option<ct::Grant>, retain: Option<bool>) -> Result<()> {
    p.engine.lower(&t, &Lowering { actor: Actor::Thing(who), new, retain }).map(drop)
}

type Row = (&'static str, usize, fn(&mut Peer, &[Tid; 3], Tid) -> Result<()>, fn(&Error) -> bool);

const ROWS: &[Row] = &[
    ("a reader writes", 2, |p, _, t| { let mut m = Mutation::new(); m.set(t, &REG, &s("x"))?; p.commit(m).map(drop) }, |e| matches!(e, Error::Permission { needs: Role::Write, .. })),
    ("a writer grants", 1, |p, who, t| p.engine.grant(&t, who[2], &grant(Role::Write)).map(drop), |e| matches!(e, Error::Permission { needs: Role::Admin, .. })),
    ("a writer removes", 1, |p, who, t| lower(p, t, who[2], None, None), |e| matches!(e, Error::Permission { needs: Role::Admin, .. })),
    ("a writer sets what is kept", 1, |p, _, t| retain(p, t, RetentionEntry { history: Some(History::Forever), ..Default::default() }), |e| matches!(e, Error::Permission { needs: Role::Admin, .. })),
    ("a thing nothing is known of is written", 0, |p, _, _| { let mut m = Mutation::new(); m.set(Tid::from_bytes([9; 15]), &REG, &s("x"))?; p.commit(m).map(drop) }, |e| matches!(e, Error::UnknownThing(_))),
    ("what is no actor is granted a role", 0, |p, _, t| { let mut m = Mutation::new(); let me = p.engine.tid(); let x = p.engine.new_thing(&mut m, me); p.commit(m)?; p.engine.grant(&t, x, &grant(Role::Read)).map(drop) }, |e| matches!(e, Error::NotActor(_))),
    ("a grant that lowers", 0, |p, who, t| p.engine.grant(&t, who[1], &grant(Role::Read)).map(drop), |e| matches!(e, Error::Misuse(_))),
    ("a lowering that raises", 0, |p, who, t| lower(p, t, who[2], Some(grant(Role::Write)), None), |e| matches!(e, Error::Misuse(_))),
    ("a lowering that says retain", 0, |p, who, t| lower(p, t, who[1], Some(grant(Role::Read)), Some(true)), |e| matches!(e, Error::Misuse(_))),
    ("the last admin goes", 0, |p, who, t| lower(p, t, who[0], None, None), |e| matches!(e, Error::LeavesNoAdmin(_))),
    ("the last admin takes a time", 0, |p, who, t| lower(p, t, who[0], Some(ct::Grant { until: Some(Time(p.engine.wall().0 + 1_000)), ..grant(Role::Admin) }), None), |e| matches!(e, Error::LeavesNoAdmin(_))),
    ("a timed admin alone stays", 0, |p, who, t| { let g = ct::Grant { until: Some(Time(p.engine.wall().0 + 1_000)), ..grant(Role::Admin) }; let mut m = Mutation::new(); let a = p.engine.new_actor_in(&mut m, who[0]); p.commit(m)?; p.engine.grant(&t, a, &g)?; lower(p, t, who[0], None, None) }, |e| matches!(e, Error::LeavesNoAdmin(_))),
    ("the public is given write", 0, |p, _, t| p.engine.grant(&t, Actor::Thing(Tid::from_bytes([0; 15])), &grant(Role::Write)).map(drop), |e| matches!(e, Error::Misuse(_))),
    ("a key actor without its keys", 0, |p, _, t| p.engine.grant(&t, Actor::Key(osis_base::KeyActorId([7; 32])), &grant(Role::Read)).map(drop), |e| matches!(e, Error::Misuse(_))),
    ("a grant without history to one who reads", 0, |p, who, t| p.engine.grant_with(&t, who[2], &grant(Role::Write), osis_engine::flows::grants::History::None).map(drop), |e| matches!(e, Error::Misuse(_))),
    ("a setting written in part", 0, |p, _, t| { let mut m = Mutation::new(); m.op(t, &ct::RETENTION, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Field(1)], op: osis_crdt::Op::Set(Value::Bool(true)) })?; p.commit(m).map(drop) }, |e| matches!(e, Error::Misuse(_))),
    ("a history of no time", 0, |p, _, t| retain(p, t, RetentionEntry { history: Some(History::AfterReplaced(0)), ..Default::default() }), |e| matches!(e, Error::Misuse(_))),
    ("writes that end as they are made", 0, |p, _, t| retain(p, t, RetentionEntry { expires: Some(0), ..Default::default() }), |e| matches!(e, Error::Misuse(_))),
    ("a value said to replace a fire", 0, |p, _, t| { let mut m = Mutation::new(); m.set(t, &REG, &s("x"))?; m.replaces(t, &REG.name(), osis_base::CommitId([7; 32]))?; p.commit(m).map(drop) }, |e| matches!(e, Error::Misuse(_))),
    ("a destruction beside a write on another thing", 0, |p, _, t| { let mut m = Mutation::new(); let me = p.engine.tid(); let x = p.engine.new_thing(&mut m, me); m.set(x, &REG, &s("x"))?.destroy(t)?; p.commit(m).map(drop) }, |e| matches!(e, Error::Misuse("a destruction is a commit of its own"))),
    ("a value of another type", 0, |p, _, t| { let mut m = Mutation::new(); m.set(t, &REG, &Value::Int(3))?; p.commit(m).map(drop) }, |e| matches!(e, Error::Path(_))),
];

#[test]
fn what_a_node_refuses_to_write() {
    let mut wrong = Vec::new();
    for (what, by, act, want) in ROWS {
        let mut w = set();
        let (held, roster) = (w.nodes[*by].engine.held_body_ids(&w.t, &REG.name()), w.nodes[*by].engine.roster(&w.t));
        match act(&mut w.nodes[*by], &w.who, w.t) {
            Err(e) if want(&e) => {}
            x => wrong.push(format!("{what}: {x:?}")),
        }
        let e = &w.nodes[*by].engine;
        // (one row grants first)
        if !what.starts_with("a timed admin") {
            assert_eq!((e.held_body_ids(&w.t, &REG.name()), e.roster(&w.t)), (held, roster), "{what}: wrote");
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    // asked to, the last admin goes
    let mut w = set();
    let (me, t) = (w.who[0], w.t);
    w.nodes[0].engine.leaving_adminless(|e| e.lower(&t, &Lowering { actor: Actor::Thing(me), new: None, retain: None })).unwrap();
}
