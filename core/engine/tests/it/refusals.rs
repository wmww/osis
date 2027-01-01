//! What a node refuses to write, and why: one act a row, with the error. Nothing of a refused act is written.

use crate::common::*;
use osis_base::{ActorId, Classified, Role, Strong, Tid, Value};
use osis_engine::flows::Lowering;
use osis_engine::{Error, Mutation, Result};
use osis_schema::History;
use osis_schema::core_types::{self as ct, RetentionEntry, RetentionSetting};

/// Node 0 made `t`, which node 1 writes and node 2 reads.
struct Set {
    nodes: Vec<Peer>,
    t: Tid,
    who: [ActorId; 3],
}

fn set() -> Set {
    let mut nodes = Nodes::new(3, 8).peers;
    let who = [0, 1, 2].map(|i| nodes[i].engine.node_actor());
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

fn lower(p: &mut Peer, t: Tid, who: ActorId, new: Option<ct::Grant>, retain: Option<bool>) -> Result<()> {
    p.engine.lower(&t, &Lowering { actor: who, new, retain }).map(drop)
}

type Row = (&'static str, usize, fn(&mut Peer, &[ActorId; 3], Tid) -> Result<()>, fn(&Error) -> bool);

const ROWS: &[Row] = &[
    ("a reader writes", 2, |p, _, t| { let mut m = Mutation::new(); m.set(t, &REG, &s("x"))?; p.commit(m).map(drop) }, |e| matches!(e, Error::Permission { needs: Role::Write, .. })),
    ("a writer grants", 1, |p, who, t| p.engine.grant(&t, who[2], &grant(Role::Write)).map(drop), |e| matches!(e, Error::Permission { needs: Role::Admin, .. })),
    ("a writer revokes", 1, |p, who, t| lower(p, t, who[2], None, None), |e| matches!(e, Error::Permission { needs: Role::Admin, .. })),
    ("a writer sets what is kept", 1, |p, _, t| retain(p, t, RetentionEntry { history: Some(History::Forever), ..Default::default() }), |e| matches!(e, Error::Permission { needs: Role::Admin, .. })),
    ("a thing nothing is known of is written", 0, |p, _, _| { let mut m = Mutation::new(); m.set(Tid::from_bytes([9; 24]), &REG, &s("x"))?; p.commit(m).map(drop) }, |e| matches!(e, Error::UnknownThing(_))),
    ("a grant that lowers", 0, |p, who, t| p.engine.grant(&t, who[1], &grant(Role::Read)).map(drop), |e| matches!(e, Error::Misuse(_))),
    ("a lowering that raises", 0, |p, who, t| lower(p, t, who[2], Some(grant(Role::Write)), None), |e| matches!(e, Error::Misuse(_))),
    ("a lowering that says retain", 0, |p, who, t| lower(p, t, who[1], Some(grant(Role::Read)), Some(true)), |e| matches!(e, Error::Misuse(_))),
    ("the last admin goes", 0, |p, who, t| lower(p, t, who[0], None, None), |e| matches!(e, Error::LeavesNoAdmin(_))),
    ("an actor nothing is known of", 0, |p, _, t| p.engine.grant(&t, ActorId::from_bytes([7; 32]), &grant(Role::Read)).map(drop), |e| matches!(e, Error::UnknownActor(_))),
    ("a grant without history to one who reads", 0, |p, who, t| p.engine.grant_with(&t, who[2], &grant(Role::Write), osis_engine::flows::grants::History::None).map(drop), |e| matches!(e, Error::Misuse(_))),
    ("a setting written in part", 0, |p, _, t| { let mut m = Mutation::new(); m.op(t, &ct::RETENTION, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Field(1)], op: osis_crdt::Op::Set(Value::Bool(true)) })?; p.commit(m).map(drop) }, |e| matches!(e, Error::Misuse(_))),
    ("a history of no time", 0, |p, _, t| retain(p, t, RetentionEntry { history: Some(History::AfterReplaced(0)), ..Default::default() }), |e| matches!(e, Error::Misuse(_))),
    ("writes that end as they are made", 0, |p, _, t| retain(p, t, RetentionEntry { expires: Some(0), ..Default::default() }), |e| matches!(e, Error::Misuse(_))),
    ("a value said to replace a fire", 0, |p, _, t| { let mut m = Mutation::new(); m.set(t, &REG, &s("x"))?; m.replaces(t, &REG.name(), osis_base::CommitId([7; 32]))?; p.commit(m).map(drop) }, |e| matches!(e, Error::Misuse(_))),
    ("a destruction beside a write on another thing", 0, |p, _, t| { let mut m = Mutation::new(); let me = p.engine.node_actor(); let x = p.engine.new_thing(&mut m, me); m.set(x, &REG, &s("x"))?.destroy(t)?; p.commit(m).map(drop) }, |e| matches!(e, Error::Misuse("a destruction is a commit of its own"))),
    ("a fire edited where fires are final", 0, |p, _, t| {
        retain(p, t, RetentionEntry { history: Some(History::Forever), r#final: true, ..Default::default() })?;
        let on = ak("t:ping~0");
        let fires = |v: &str| { let mut m = Mutation::new(); m.op(t, &on, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Set(s(v)) }).unwrap(); m };
        let first = p.commit(fires("one"))?.unwrap();
        let mut m = fires("two");
        m.replaces(t, &on, first)?;
        p.commit(m).map(drop)
    }, |e| matches!(e, Error::Misuse(_))),
    ("a role beside a value", 0, |p, _, t| { let mut m = Mutation::new(); m.set(t, &REG, &s("x"))?; m.op(t, &ct::ROLES, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Remove(Value::Bytes(vec![7; 32])) })?; p.commit(m).map(drop) }, |e| matches!(e, Error::Data(_))),
    ("a thing nothing holds", 0, |p, who, _| { let mut m = Mutation::new(); m.create(p.engine.thing_record(who[0], None)); p.commit(m).map(drop) }, |e| matches!(e, Error::NotHeld(_))),
    ("a thing made twice", 0, |p, _, t| { let mut m = Mutation::new(); m.create(p.engine.get_typed(&t, &ct::CREATED)?.unwrap()); m.set(t, &REG, &s("x"))?; p.commit(m).map(drop) }, |e| matches!(e, Error::Misuse("thing already exists"))),
    ("a thing that ended before it was made", 0, |p, who, _| { let mut m = Mutation::new(); p.engine.new_expiring_thing(&mut m, who[0], Some(T0)); p.clock.advance(1_000); p.commit(m).map(drop) }, |e| matches!(e, Error::Clash(_))),
    ("a thing that ends, made in a commit of roles", 0, |p, who, _| { let mut m = Mutation::new(); let at = osis_base::Time(p.engine.wall().0 + 60_000); let x = p.engine.new_expiring_thing(&mut m, who[0], Some(at)); m.op(x, &ct::ROLES, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Remove(Value::Bytes(vec![7; 32])) })?; p.commit(m).map(drop) }, |e| matches!(e, Error::Clash(_))),
    ("an ephemeral value in a durable commit", 0, |p, _, t| { let mut m = Mutation::new(); m.set(t, &LOG, &Value::List(vec![s("x")]))?; p.engine.commit(m).map(drop) }, |e| matches!(e, Error::Misuse(_))),
    ("a value of another type", 0, |p, _, t| { let mut m = Mutation::new(); m.set(t, &REG, &Value::Int(3))?; p.commit(m).map(drop) }, |e| matches!(e, Error::Path(_))),
];

#[test]
fn what_a_node_refuses_to_write() {
    let mut wrong = Vec::new();
    for (what, by, act, want) in ROWS {
        let mut w = set();
        let (held, grants) = (w.nodes[*by].engine.held_body_ids(&w.t, &REG.name()), w.nodes[*by].engine.grants(&w.t));
        match act(&mut w.nodes[*by], &w.who, w.t) {
            Err(e) if want(&e) => {}
            x => wrong.push(format!("{what}: {x:?}")),
        }
        let e = &w.nodes[*by].engine;
        assert_eq!((e.held_body_ids(&w.t, &REG.name()), e.grants(&w.t)), (held, grants), "{what}: wrote");
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    // asked to, the last admin goes
    let mut w = set();
    let (me, t) = (w.who[0], w.t);
    w.nodes[0].engine.leaving_adminless(|e| e.lower(&t, &Lowering { actor: me, new: None, retain: None })).unwrap();
}

// spec/history.md §3 Waiting for the setting: a node that knows of a setting it does not hold writes nothing until it comes.
#[test]
fn a_write_waits_for_the_setting_it_is_under() {
    let mut w = set();
    let writes = |p: &mut Peer| { let mut m = Mutation::new(); m.set(w.t, &REG, &s("x")).unwrap(); p.commit(m) };
    let mut m = Mutation::new();
    m.set(w.t, &REG, &s("kept")).unwrap();
    m.set(w.t, &ct::RETENTION, &RetentionSetting { default: Some(History::Forever.into()), ..Default::default() }).unwrap();
    let c = w.nodes[0].commit(m).unwrap().unwrap();
    let whole = w.nodes[0].engine.package(&c).unwrap().unwrap();
    let mut b = osis_commit::CommitBlob::decode(&whole.bytes).unwrap();
    let setting = b.header.aspect_index(&w.t, ct::RETENTION.name().as_str()).unwrap();
    b.parts.retain(|p| p.ai != setting);
    w.nodes[1].receive(&Package { bytes: b.encode(), ..whole.clone() }).unwrap();
    assert!(matches!(writes(&mut w.nodes[1]), Err(Error::Permission { needs: Role::Write, .. })));
    w.nodes[1].receive(&whole).unwrap();
    writes(&mut w.nodes[1]).unwrap().unwrap();
}

// spec/commits.md §4 Judged alone: a commit none of whose parts is any good is refused as it comes, nothing of it held.
#[test]
fn a_commit_of_bad_parts_alone_is_not_held() {
    let mut w = set();
    w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    let ts = osis_base::Ts::make(w.nodes[1].engine.wall(), 0).unwrap();
    let mut cb = osis_commit::CommitBuilder::new(osis_commit::Kind::Content, ts, osis_commit::Form::Session([9; 16]));
    let mut part = osis_commit::AspectWrite::new(w.t, REG.name(), 1, 2, osis_base::encode(&Value::List(vec![s("no delta")])));
    part.purge_by = osis_base::PurgeBy::Writer;
    cb.aspects.push(part);
    let b = sign(&mut w.nodes[1], cb);
    let e = &mut w.nodes[0].engine;
    let got = e.ingest(&b.encode(), Vec::new());
    assert!(got.as_ref().is_err_and(|e| e.class() == osis_base::ErrorClass::BadInput), "{got:?}");
    assert!(!e.holds_commit(&b.id()) && !e.pends(&b.id()));
}

// spec/validity.md §2: a write its own node judges invalid is refused, not sent: one dated before its writer could write.
#[test]
fn a_write_dated_before_its_role_is_refused() {
    let mut w = set();
    w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    w.nodes[0].engine.grant(&w.t, w.who[2], &grant(Role::Write)).unwrap();
    for x in on(&mut w.nodes[0], &w.t) {
        w.nodes[2].receive(&x).unwrap();
    }
    w.nodes[2].engine.passes_in_flight(&Default::default()).unwrap();
    let writes = |p: &mut Peer, at: osis_base::Time| { let mut m = Mutation::new(); m.set(w.t, &REG, &s("x")).unwrap().dated(osis_base::Ts::make(at, 0).unwrap()); p.commit(m) };
    w.nodes[2].clock.advance(1_000);
    let (then, now) = (osis_base::Time(T0.0 + 500), w.nodes[2].engine.wall());
    assert!(matches!(writes(&mut w.nodes[2], then), Err(Error::Permission { .. })));
    writes(&mut w.nodes[2], now).unwrap().unwrap();
}

/// What one bends in a role commit: the part on this aspect, from what it reads, and what the header says.
type Bend = (&'static str, &'static str, fn(Value, &mut osis_commit::RoleHead, Sign) -> osis_crdt::Fragment);

/// Writes fragments under the dots of the commit bent.
#[derive(Clone)]
struct Sign {
    writer: osis_crdt::Writer,
    ts: osis_base::Ts,
    on: &'static str,
    to: ActorId,
}

impl Sign {
    fn makes(mut self, v: &Value) -> osis_crdt::Fragment {
        osis_crdt::create(&mut self.writer, &osis_schema::core_schema().view(self.on).unwrap(), v).unwrap()
    }
    fn does(self, st: &osis_crdt::Fragment, path: Vec<osis_crdt::PathSeg>, op: osis_crdt::Op) -> osis_crdt::Fragment {
        let mut b = osis_crdt::DeltaBuilder::new(st, self.writer);
        b.apply(&osis_crdt::PathOp { path, op }, &osis_schema::core_schema().view(self.on).unwrap()).unwrap();
        b.finish().unwrap().0
    }
}

const fn bends() -> &'static [Bend] {
    &[
        ("a grant of no role", "roles.0", |v, _, s| s.makes(&beside(v, Value::Bytes(vec![7; 32]), |_| Value::Map([(Value::Int(1), Value::Bool(true))].into())))),
        ("an entry of no actor", "roles.0", |v, _, s| s.makes(&beside(v, Value::Bytes(vec![7; 7]), |g| g))),
        ("a write inside another's entry", "roles.0", |v, _, s| {
            let Value::Map(m) = &v else { panic!("{v:?}") };
            let other = osis_crdt::Writer::new(s.ts, osis_crdt::Source::commit(osis_base::CommitId([1; 32])), 1);
            let st = Sign { writer: other, ..s.clone() }.makes(&v);
let (k, g) = m.iter().next().unwrap();
            s.does(&st, vec![osis_crdt::PathSeg::Key(k.clone())], osis_crdt::Op::Replace(g.clone()))
        }),
        ("a retain said of a grant", "roles.0", |v, h, s| {
            h.retains = vec![s.to];
            s.makes(&v)
        }),
        ("a retain said of who is not revoked", "roles.0", |v, h, s| {
            h.retains = vec![ActorId::from_bytes([7; 32])];
            s.makes(&v)
        }),
        ("a key part that adds nothing", "keys.0", |_, _, s| s.makes(&Value::Map([].into()))),
        ("a key part that takes away", "keys.0", |v, _, s| s.does(&Default::default(), vec![], osis_crdt::Op::Replace(v))),
        ("a key part that takes its kind of thing away", "keys.0", |v, _, s| {
            let Value::Map(m) = &v else { panic!("{v:?}") };
            s.does(&Default::default(), vec![osis_crdt::PathSeg::Field(0)], osis_crdt::Op::Replace(m.get(&Value::Int(0)).unwrap().clone()))
        }),
        ("a key under another's ID", "keys.0", |v, _, s| s.makes(&entry(&v, |f, m| if f == Value::Int(0) { (f, entry(&m, |_, r| (Value::Bytes(vec![7; 32]), r))) } else { (f, m) }))),
        ("a secret part that adds nothing", "secrets.0", |_, _, s| s.makes(&Value::Map([].into()))),
    ]
}

// spec/commits.md §4, spec/keys.md §1, spec/permissions.md §2.1: whoever is handed a role commit a part of which says what
// none may holds nothing of that part; the same commit with nothing bent is held whole.
#[test]
fn what_a_role_commit_may_not_say() {
    let mut wrong = Vec::new();
    for (what, on, bend) in bends() {
        for bent in [false, true] {
            let mut w = set();
            w.nodes.iter().for_each(|p| p.clock.advance(1_000));
            let before = w.nodes[0].engine.commit_ids();
            // a revoke makes a key anew, a grant none
            match *on {
                "roles.0" => w.nodes[0].engine.grant(&w.t, w.who[2], &grant(Role::Write)).map(drop).unwrap(),
                _ => lower(&mut w.nodes[0], w.t, w.who[2], None, None).unwrap(),
            }
            let all: Vec<_> = w.nodes[0].engine.commit_ids().into_iter().filter(|c| !before.contains(c)).collect();
            let honest = all.iter().map(|c| w.nodes[0].engine.package(c).unwrap().unwrap()).map(|p| osis_commit::CommitBlob::decode(&p.bytes).unwrap()).find(|b| b.header.aspects.iter().any(|a| a.ak.as_str() == *on)).unwrap();
            let h = &honest.header;
            let mut cb = osis_commit::CommitBuilder::new(h.kind, h.ts, h.form);
            let mut role = h.role.clone().unwrap();
            for p in &honest.parts {
                let a = &h.aspects[p.ai];
                let mut delta = p.delta.to_vec();
                let mut hi = a.hi;
                if bent && a.ak.as_str() == *on {
                    let src = h.form.own_source(h.author(), osis_base::CommitId([0; 32]));
                    let s = Sign { writer: osis_crdt::Writer::new(h.ts, src, a.lo), ts: h.ts, on, to: w.who[2] };
                    let fragment = bend(read(&honest, p.ai).unwrap(), &mut role, s);
                    hi = 1_000;
                    delta = osis_crdt::encode_delta(&osis_crdt::Delta { nonce: [7; 16], fragment }, &osis_commit::writer_ctx(h.form, h.kind, h.ts, h.author(), a.lo, hi), None).unwrap();
                }
                let mut x = osis_commit::AspectWrite::new(a.tid, a.ak.clone(), a.lo, hi, delta);
                x.purge_by = a.purge_by;
                cb.aspects.push(x);
            }
            cb.role = Some(role);
            cb.list = h.list.as_ref().map(|l| l.iter().copied().collect());
            let b = sign(&mut w.nodes[0], cb);
            let e = &mut w.nodes[1].engine;
            let got = e.ingest(&b.encode(), Vec::new());
            let ai = b.header.aspect_index(&w.t, on).unwrap();
            let held = e.package(&b.id()).unwrap().is_some_and(|p| osis_commit::CommitBlob::decode(&p.bytes).unwrap().part(ai).is_some());
            // (its grants are the commit: without them nothing of it is held)
            if held == bent || e.holds_commit(&b.id()) == (bent && *on == "roles.0") || e.pends(&b.id()) {
                wrong.push(format!("{what}, bent {bent}: {got:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Map `v` of one entry with another under `k`, which holds what `f` makes of the first's value.
fn beside(v: Value, k: Value, f: impl Fn(Value) -> Value) -> Value {
    let Value::Map(m) = &v else { panic!("{v:?}") };
    let (k0, x) = m.iter().next().unwrap();
    Value::Map([(k0.clone(), x.clone()), (k, f(x.clone()))].into())
}

/// Map `v` with each entry as `f` has it.
fn entry(v: &Value, f: impl Fn(Value, Value) -> (Value, Value)) -> Value {
    let Value::Map(m) = v else { panic!("{v:?}") };
    Value::Map(m.iter().map(|(k, x)| f(k.clone(), x.clone())).collect())
}
