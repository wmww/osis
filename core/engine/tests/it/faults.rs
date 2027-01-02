//! Faults of the node's own device and of its own work, at every point of every operation
//! (notes/local-store.md, Failed writes, Failed reads; spec/commits.md §4: a node applies in one storage
//! transaction). An operation is all done or not at all; given again where it was not, and what is due done,
//! the node ends where one nothing failed at ends.

use crate::common::*;
use osis_base::{Tid, CommitId, Role, Strong, Value};
use osis_commit::Record;
use osis_crdt::{Op, PathOp, PathSeg};
use osis_engine::engine::{Step, Steps};
use osis_engine::flows::Lowering;
use osis_engine::{Error, Mutation, Result};
use osis_schema::core_types as ct;
use osis_store::{Error as Store, Fault, StoreConfig};
use std::collections::BTreeSet;

/// `v` with each byte string as its length: an operation given again draws its keys and ids anew.
fn shape(v: &Value) -> String {
    let list = |mut xs: Vec<String>| {
        xs.sort();
        xs.join(", ")
    };
    match v {
        Value::Bytes(b) => format!("{} bytes", b.len()),
        Value::Map(m) => format!("{{{}}}", list(m.iter().map(|(k, v)| format!("{}: {}", shape(k), shape(v))).collect())),
        Value::Set(x) => format!("{{{}}}", list(x.iter().map(shape).collect())),
        Value::List(x) => format!("{:?}", x.iter().map(shape).collect::<Vec<_>>()),
        Value::Enum(n, x) => format!("{n}({})", x.as_deref().map_or(String::new(), shape)),
        v => format!("{v:?}"),
    }
}

/// Nodes: 0 made everything, 1 is an admin of it and 2 writes; 3 writes `t` and reads nothing of the actor
/// `m`, which 1 and 2 read and which reads `t`, `x` and the actor `y`, 3's to write and no concern of 1's.
struct Sweep {
    nodes: Vec<Peer>,
    t: Tid,
    x: Tid,
    m: Tid,
    y: Tid,
    /// What each commit of 0, 1 and 2 was when made, and the records of actors, oldest first.
    made: Vec<Sent>,
    how: How,
    /// The kinds of step met.
    kinds: BTreeSet<Step>,
}

/// What one node gives another.
#[derive(Clone)]
enum Sent {
    Commit(Package),
    Record(Record),
}

impl Sent {
    fn held(&self, p: &Peer) -> bool {
        match self {
            Sent::Commit(x) => p.engine.holds_commit(&x.id) || p.engine.pends(&x.id),
            Sent::Record(r) => p.engine.actor_records().contains(&r.id()),
        }
    }
    fn is(&self, p: &mut Peer) -> Result<()> {
        match self {
            Sent::Commit(x) => p.receive(x).map(drop),
            Sent::Record(r) => try_take(p, r).map(drop).and_then(|()| p.reexamine()),
        }
    }
}

/// What fails.
#[derive(Clone, Copy, PartialEq)]
enum How {
    Nothing,
    /// Each durable write.
    Writes,
    /// So many of an operation's reads, evenly spread.
    Reads(u64),
    /// Each step of its work (`Tx::step`).
    Steps,
}

/// What node `p` shows of `things`, with no id an operation given again draws anew.
fn seen(p: &mut Peer, things: &[Tid]) -> Vec<String> {
    let e = &mut p.engine;
    let mut out = vec![format!("pending {:?}", e.pending().iter().map(|x| format!("{:?}", x.1)).collect::<BTreeSet<_>>())];
    for (i, t) in things.iter().enumerate() {
        out.push(format!("{i}: held {} keys {:?}", e.closure_holds(t), e.keys_stand(t)));
        out.extend(e.grants(t).iter().map(|(a, g)| format!("{i}: {a:?} {:?}", g.role)));
        for ak in e.aspects(t).unwrap() {
            let v = e.get_full(t, &ak).unwrap();
            out.push(format!("{i}: {} {} bodies {}", ak.as_str(), v.as_ref().map_or(String::new(), shape), e.held_bodies(t, &ak)));
        }
        out.push(format!("{i}: refs {:?}", e.references_to(t).unwrap().iter().map(|r| (r.source, r.ak.clone(), r.kind, r.count)).collect::<Vec<_>>()));
    }
    out
}

/// Does what is due: what the clock turned, a pass ended, what a lost role gave dropped, and what is
/// missing fetched from those who have `made`.
fn rest(p: &mut Peer, made: &[Sent]) {
    p.tick().unwrap();
    // (one that waited in memory went with a restart: sync opens its entry again)
    for x in made.iter().filter(|x| matches!(x, Sent::Record(_)) && !x.held(p)).collect::<Vec<_>>() {
        x.is(p).unwrap();
    }
    fetch(p, made).unwrap();
    p.engine.passes_in_flight(&BTreeSet::new()).unwrap();
    p.engine.role_duties().unwrap();
    // as sync does once its entries went
    let left = p.engine.left_closure();
    p.engine.released(&left).unwrap();
    p.reexamine().unwrap();
    fetch(p, made).unwrap();
}

/// The parts missing of commits held, from those who have `made`: whole, so grant parts nothing here rests on come
/// too, and leave once their pass ends.
fn fetch(p: &mut Peer, made: &[Sent]) -> Result<()> {
    let missing = p.engine.commit_parts_missing();
    let commits = made.iter().filter_map(|x| if let Sent::Commit(x) = x { Some(x) } else { None });
    for pk in commits.filter(|x| missing.get(&x.id).is_some_and(|m| !m.is_empty())) {
        p.receive(pk)?;
    }
    Ok(())
}

impl Sweep {
    fn new() -> Sweep {
        let mut nodes = Nodes::new(4, 3).peers;
        let who: Vec<osis_base::ActorId> = nodes.iter().map(|p| p.engine.node_actor()).collect();
        let e = &mut nodes[0].engine;
        let [m, t, x, y] = [true, false, false, true].map(|actor| {
            let mut b = Mutation::new();
            let t = e.new_thing(&mut b, who[0]);
            e.commit(b).unwrap();
            if actor {
                e.make_actor(&t).unwrap();
            }
            t
        });
        let f = *e.actors_of(&m).first().unwrap();
        for p in &mut nodes[1..] {
            for s in [t, x] {
                p.engine.hold(Strong(s)).unwrap();
            }
        }
        for i in [1, 2] {
            nodes[i].engine.hold(Strong(m)).unwrap();
        }
        nodes[3].engine.hold(Strong(y)).unwrap();
        let mut w = Sweep { nodes, t, x, m, y, made: Vec::new(), how: How::Nothing, kinds: BTreeSet::new() };
        for (on, to, role) in [(m, 1, Role::Admin), (m, 2, Role::Read), (t, 1, Role::Admin), (t, 2, Role::Write), (t, 3, Role::Write), (x, 1, Role::Admin), (y, 3, Role::Write)] {
            w.nodes[0].engine.grant(&on, who[to], &grant(role)).unwrap();
            w.advance(1_000);
        }
        for on in [t, x, y] {
            w.nodes[0].engine.grant(&on, f, &grant(Role::Read)).unwrap();
            w.advance(1_000);
        }
        let mut b = Mutation::new();
        b.set(t, &ct::RETENTION, &ct::RetentionSetting { default: Some(ct::RetentionEntry { history: Some(osis_schema::History::Forever), ..Default::default() }), history_holds_targets: true, ..Default::default() }).unwrap();
        fill(&mut b, t, 0, 60);
        w.nodes[0].commit(b).unwrap();
        w.tell();
        w
    }

    fn advance(&mut self, ms: u64) {
        self.nodes.iter().for_each(|p| p.clock.advance(ms));
    }

    /// Notes what the nodes wrote on the things.
    fn note(&mut self) -> Vec<Sent> {
        let things = [self.t, self.x, self.m, self.y];
        let mut new = Vec::new();
        for p in &mut self.nodes {
            let known: BTreeSet<_> = self.made.iter().chain(&new).filter_map(|x| if let Sent::Record(r) = x { Some(r.id()) } else { None }).collect();
            for r in p.engine.actor_records().into_iter().filter(|r| !known.contains(r)) {
                new.push(Sent::Record(p.engine.record(&r).unwrap().unwrap()));
            }
            let ids: Vec<CommitId> = p.engine.commit_ids().into_iter().filter(|c| !self.made.iter().chain(&new).any(|x: &Sent| matches!(x, Sent::Commit(x) if x.id == *c))).collect();
            let mut ids: Vec<_> = ids.into_iter().map(|c| (p.engine.header(&c).unwrap(), c)).filter(|(h, _)| h.aspects.iter().any(|a| things.contains(&a.tid))).collect();
            ids.sort_by_key(|(h, c)| (h.ts, *c));
            new.extend(ids.iter().map(|(_, c)| Sent::Commit(p.engine.package(c).unwrap().unwrap())));
        }
        self.made.extend(new.iter().cloned());
        new
    }

    /// Everyone has everything until nothing new is written.
    fn tell(&mut self) {
        loop {
            self.note();
            for p in &mut self.nodes {
                let pass = p.engine.open_pass();
                for x in self.made.iter().filter(|x| !x.held(p)).collect::<Vec<_>>() {
                    x.is(p).unwrap();
                }
                p.engine.close_pass(pass).unwrap();
                rest(p, &self.made);
            }
            if self.note().is_empty() {
                return;
            }
        }
    }

    /// `op` at node `at`, failing in every way of `how`, then as it is. `again`: done twice it is as done
    /// once, and it may take several transactions.
    fn op(&mut self, name: &str, at: usize, again: bool, op: impl Fn(&mut Peer) -> Result<()>) {
        self.advance(1_000);
        let things = [self.t, self.x, self.m, self.y];
        let here = &mut self.nodes[at];
        if self.how == How::Nothing {
            return op(here).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        let cold = StoreConfig { node_cache: 1, unit_cache_bytes: 0, ..StoreConfig::default() };
        if let How::Reads(_) = self.how {
            here.restart_with(0, cold).unwrap();
        }
        let before = here.engine.index_digest();
        // what a start alone moves (sync's entries fetched again bring parts let go back for a pass): whether an
        // operation landed reads against it
        let started = {
            let mut q = here.copy().unwrap();
            q.restart(0).unwrap();
            q.engine.index_digest()
        };
        let mut p = here.copy().unwrap();
        let faults = |p: &Peer| p.backend.faults().clone();
        faults(&p).at(u64::MAX, Fault::Fail);
        faults(&p).fail_read(0, false);
        p.engine.core.faults.steps = Some(Default::default());
        op(&mut p).unwrap_or_else(|e| panic!("{name}: {e}"));
        let (writes, reads, steps) = (faults(&p).writes(), faults(&p).fail_read(0, false), p.engine.core.faults.steps.take().unwrap_or_default().run);
        self.kinds.extend(&steps);
        assert!(writes > 0 || matches!(self.how, How::Reads(_)), "{name} writes");
        rest(&mut p, &self.made);
        let want = seen(&mut p, &things);
        let cases: Vec<(u64, Option<Fault>, bool)> = match self.how {
            // an operation done again whatever came of it meets one fault a write
            How::Nothing => unreachable!(),
            How::Writes => (0..writes).flat_map(|n| [Fault::Crash, Fault::Fail, Fault::Unsynced].into_iter().enumerate().filter(move |(i, _)| !again || *i as u64 == n % 3).map(move |(_, f)| (n, Some(f), false))).collect(),
            How::Reads(most) => {
                let step = reads / most + 1;
                (step.div_ceil(2)..=reads).step_by(step as usize).enumerate().map(|(i, n)| (n, None, i % 2 == 1)).collect()
            }
            How::Steps => (0..steps.len() as u64).flat_map(|n| [(n, None, false), (n, None, true)]).collect(),
        };
        // a step that failed leaves the same whether it had run or not
        let mut unrun = None;
        for (n, fault, flag) in cases {
            let what = format!("{name}, {} {n} {}", fault.map_or(if self.how == How::Steps { "step" } else { "read" }.to_string(), |f| format!("{f:?} at write")), if flag { "and all after, or run" } else { "" });
            let mut p = here.copy().unwrap();
            let f = faults(&p);
            match (self.how, fault) {
                (_, Some(x)) => f.at(n, x),
                (How::Steps, _) => {
                    p.engine.core.faults.steps = Some(Steps { fault: Some((n as usize, flag)), ..Default::default() });
                }
                _ => drop(f.fail_read(n, flag)),
            }
            let r = op(&mut p);
            p.engine.core.faults.steps = None;
            f.fail_read(0, false);
            let (crashed, closed) = (f.crashed(), p.engine.closed());
            f.revive();
            match self.how {
                How::Steps => {
                    assert!(!closed, "{what}: closes the node");
                    let rows: Vec<_> = p.engine.census().unwrap().into_iter().map(|(k, v)| (k, v.0)).collect();
                    match (flag, unrun.take()) {
                        (true, Some(was)) => assert_eq!(rows, was, "{what}: rows left of a step undone"),
                        _ => unrun = Some(rows),
                    }
                }
                How::Nothing => unreachable!(),
                How::Writes => assert!(closed || crashed || r.is_ok() || r.as_ref().is_err_and(Error::is_store), "{what}: {r:?}"),
                How::Reads(_) => {
                    let ok = matches!(&r, Err(e) if e.is_store()) || r.is_ok();
                    assert!(ok, "{what}: {r:?}");
                    if !closed && r.is_err() && !again {
                        assert_eq!(p.engine.index_digest().first_diff(&before), None, "{what}: left a change");
                    }
                }
            }
            if closed {
                let got = p.engine.get(&things[0], &REG.name());
                assert!(matches!(got, Err(Error::Store(Store::Broken))), "{what}: a closed node answers: {got:?}");
            }
            p.backend.power_cut();
            p.root.power_cut();
            if fault == Some(Fault::Crash) {
                // and once more as it starts
                f.at(0, Fault::Crash);
                let _ = p.restart(n);
                f.revive();
            }
            p.restart(n).unwrap_or_else(|e| panic!("{what}: opening again: {e}"));
            p.engine.check_index();
            let landed = p.engine.index_digest().first_diff(&started).is_some();
            if !again && self.how != How::Steps {
                assert!(landed || r.is_err(), "{what}: answered done, and is not");
                assert!(!landed || r.is_ok() || crashed || matches!(r, Err(Error::Store(Store::Unknown))), "{what}: answered {r:?}, and is done");
            }
            if again || !landed {
                op(&mut p).unwrap_or_else(|e| panic!("{what}, again: {e}"));
            }
            rest(&mut p, &self.made);
            let got = seen(&mut p, &things);
            let differ: Vec<_> = got.iter().filter(|x| !want.contains(x)).chain(want.iter().filter(|x| !got.contains(x))).collect();
            assert!(got == want, "{what}: got, then want: {differ:#?}");
        }
        op(here).unwrap();
    }

    fn take(&mut self, name: &str, at: usize, x: &Sent) {
        self.op(name, at, true, |p| x.is(p));
    }
}

/// `n` entries of the paged map.
fn fill(m: &mut Mutation, t: Tid, from: usize, n: usize) {
    for i in from..from + n {
        m.op(t, &BIG, PathOp { path: vec![PathSeg::Key(s(&format!("key {i:04}")))], op: Op::Put(s(&format!("{i} {}", "x".repeat(60)))) }).unwrap();
    }
}

fn set(p: &mut Peer, t: Tid, k: &osis_schema::Aspect<Value>, v: &str) -> Result<Option<CommitId>> {
    let mut m = Mutation::new();
    m.set(t, k, &s(v))?;
    p.commit(m)
}

const KEPT: osis_schema::Aspect<Value> = osis_schema::Aspect::new("t:kept.0", &TEST);
const GONE: osis_schema::Aspect<Value> = osis_schema::Aspect::new("t:gone.0", &TEST);
const GONE2: osis_schema::Aspect<Value> = osis_schema::Aspect::new("t:gone2.0", &TEST);

/// Which operations fail; the rest are done as they are.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    /// Of one who writes.
    Writing,
    /// Of one who hears late, the last first.
    Hearing,
    /// Removals, and what they rotate.
    Revoking,
    /// Of the one revoked, and of who follows the log of an actor it was revoked from.
    Told,
    /// What goes by itself.
    Leaving,
}

/// Every operation of a node up to the end of `part`, those of `part` each failing as `how` says: the kinds of step
/// met. What follows is as in every sweep: a failing copy is let go, and the node goes on as one nothing failed at.
fn sweep(how: How, part: Part) -> BTreeSet<Step> {
    let mut w = Sweep::new();
    let of = |p: Part| if p == part { how } else { How::Nothing };
    let (t, x, m) = (w.t, w.x, w.m);
    let who: Vec<osis_base::ActorId> = w.nodes.iter().map(|p| p.engine.node_actor()).collect();
    let secret = set(&mut w.nodes[0], t, &KEPT, "secret").unwrap().unwrap();
    for v in ["old", "mistake"] {
        set(&mut w.nodes[0], t, &GONE2, v).unwrap();
        w.advance(1_000);
    }
    let Some(Sent::Commit(Package { id: mistake, .. })) = w.note().pop() else { unreachable!() };
    w.tell();
    w.nodes[1].engine.snapshot(&t, &KEPT.name()).unwrap().unwrap();
    w.tell();

    w.how = of(Part::Writing);
    w.op("a write of a paged state", 0, false, |p| {
        let mut b = Mutation::new();
        fill(&mut b, t, 30, 3);
        b.op(t, &ak("t:refs.0"), PathOp { path: vec![], op: Op::Add(Value::Strong(x)) })?;
        p.commit(b).map(drop)
    });
    w.op("a chunked value naming a thing", 0, false, |p| {
        let mut b = Mutation::new();
        let v = Value::Map([(s("long"), Value::Bytes((0..200_000u64).map(|i| (i * i / 7) as u8).collect())), (s("to"), Value::Weak(x))].into());
        b.set(t, &ak("x:large.0"), &v)?;
        p.commit(b).map(drop)
    });
    w.op("the value gone", 0, false, |p| {
        let mut b = Mutation::new();
        b.op(t, &ak("x:large.0"), PathOp { path: vec![], op: Op::RemoveAspect })?;
        p.commit(b).map(drop)
    });
    w.op("a purge", 0, false, |p| {
        let mut b = Mutation::new();
        b.set(t, &KEPT, &s("public"))?;
        b.purge_commit(secret, t, ak("t:kept.0"));
        p.commit(b).map(drop)
    });
    w.op("a purge bringing back what was replaced", 0, false, |p| {
        let mut b = Mutation::new();
        b.purge_commit(mistake, t, GONE2.name());
        p.commit(b).map(drop)
    });
    w.op("a write that expires", 0, false, |p| {
        let mut b = Mutation::new();
        b.set(t, &REG, &s("brief"))?;
        b.expires(t, &REG, osis_base::Time(p.engine.wall().0 + 3_600_000))?;
        p.commit(b).map(drop)
    });
    w.op("a setting purging what is replaced", 0, false, |p| {
        let mut b = Mutation::new();
        b.set(x, &ct::RETENTION, &ct::RetentionSetting { default: Some(ct::RetentionEntry::PURGE_ON_REPLACE), ..Default::default() })?;
        b.set(x, &GONE, &s("secret"))?;
        p.commit(b).map(drop)
    });
    w.op("a write purging what it replaces", 0, false, |p| set(p, x, &GONE, "public").map(drop));
    w.op("a snapshot", 0, false, |p| p.engine.snapshot(&t, &BIG.name()).map(drop));
    w.op("an undo", 0, false, |p| {
        let c = p.engine.commit_ids().into_iter().filter_map(|c| p.engine.header(&c).map(|h| (h.ts, c, h))).filter(|(_, _, h)| h.aspects.iter().any(|a| a.ak == BIG.name() && a.tid == t) && h.aspects.len() == 2).max_by_key(|x| x.0).unwrap().1;
        p.engine.revert(&c).map(drop)
    });
    for role in [Role::Read, Role::Write] {
        w.op("a grant", 0, false, |p| p.engine.grant(&x, who[3], &grant(role)).map(drop));
    }

    if part == Part::Writing {
        return w.kinds;
    }
    // everything node 0 wrote, the last first: most waits for what it rests on
    w.how = of(Part::Hearing);
    let mut late = w.note();
    late.reverse();
    assert!(late.len() >= 8, "{}", late.len());
    for (i, pk) in late.iter().enumerate() {
        w.take(&format!("arrival {i} of {}", late.len()), 1, pk);
    }
    w.tell();

    if part == Part::Hearing {
        return w.kinds;
    }
    w.how = of(Part::Revoking);
    // a write of one revoked since, which node 1 has: it owes a vouch
    set(&mut w.nodes[2], t, &REG, "unseen").unwrap();
    for pk in &w.note() {
        w.take("a write", 1, pk);
    }
    let lower = |on: Tid, a: osis_base::ActorId| move |p: &mut Peer| p.engine.lower(&on, &Lowering { actor: a, new: None, retain: None }).map(drop);
    w.op("a revoke from a thing", 0, false, lower(t, who[2]));
    for pk in &w.note() {
        w.take("the revoke at a witness", 1, pk);
    }
    // by one who may not write `y`: whoever may rotates it, once it has heard
    w.op("a revoke from an actor", 1, false, lower(m, who[2]));
    w.op("a write under a new key", 1, false, |p| set(p, t, &KEPT, "after").map(drop));
    let new = w.note();
    assert!(new.len() >= 3, "{}", new.len());
    for (i, pk) in new.iter().enumerate() {
        w.take(&format!("the revoke's commit {i} at another admin"), 0, pk);
    }
    if part == Part::Revoking {
        return w.kinds;
    }
    w.how = of(Part::Told);
    for (i, pk) in new.iter().enumerate() {
        w.take(&format!("the revoke's commit {i} at the one revoked"), 2, pk);
    }
    w.op("keys lost", 2, true, |p| {
        p.engine.passes_in_flight(&BTreeSet::new())?;
        p.engine.role_duties().map(drop)
    });
    assert_eq!(w.nodes[2].engine.keys_stand(&m).1, 0, "nothing opens");
    // node 3 follows the actor's log, and seals to its new key when its pass ends
    let made = w.made.clone();
    for x in &new {
        w.op("a log followed", 3, true, |p| {
            x.is(p)?;
            fetch(p, &made)?;
            p.engine.passes_in_flight(&BTreeSet::new())
        });
    }
    w.op("a follower's write", 3, false, |p| set(p, t, &REG, "by three").map(drop));
    w.tell();
    for i in [0, 1, 3] {
        assert_eq!(w.nodes[i].engine.get(&t, &REG.name()).unwrap(), Some(s("by three")), "node {i}");
    }
    if part == Part::Told {
        return w.kinds;
    }
    w.how = of(Part::Leaving);
    w.op("a thing let go", 1, true, |p| {
        p.engine.unhold(Strong(x))?;
        let left = p.engine.left_closure();
        p.engine.released(&left)
    });
    w.op("a write, and an open", 1, true, |p| {
        set(p, t, &REG, "opened")?;
        p.restart(0)
    });
    w.advance(2 * 86_400_000);
    w.op("what the clock turned", 0, true, Peer::tick);
    w.op("a revoke from an actor, rotating what it reads", 0, false, lower(m, who[1]));
    w.op("a destruction", 0, false, |p| {
        let mut b = Mutation::new();
        b.purge(osis_commit::PurgeItem::Aspect { tid: x, ak: ct::CREATED.name() });
        p.commit(b).map(drop)
    });
    w.kinds
}

macro_rules! sweeps {
    ($($name:ident: $part:ident $kinds:expr,)*) => {
        $(mod $name {
            use super::*;

            #[test]
            fn a_failed_write_anywhere_leaves_all_or_nothing() {
                sweep(How::Writes, Part::$part);
            }

            #[test]
            fn a_failed_read_is_never_an_answer() {
                sweep(How::Reads(4), Part::$part);
            }

            #[test]
            #[ignore = "property"]
            fn a_failed_read_at_every_read_plain() {
                sweep(How::Reads(osis_base::testenv::large_n(150)), Part::$part);
            }

            // spec/commits.md §4 No local error from peer bytes; notes/engine.md, Atomic steps: work that
            // fails for a fault of this node is set aside alone, leaves nothing of itself, and is done at the
            // next open.
            #[test]
            fn a_fault_in_any_step_is_set_aside_alone() {
                assert_eq!(sweep(How::Steps, Part::$part), $kinds.into(), "the kinds of step met");
            }
        })*
    };
}

sweeps! {
    writing: Writing [Step::Part, Step::Cover, Step::Resnapshot],
    hearing: Hearing [Step::Part, Step::Commit],
    revoking: Revoking [Step::Commit, Step::Part, Step::Told, Step::Keys, Step::Vouches, Step::Drop],
    told: Told [Step::Commit, Step::Part, Step::Told, Step::Keys, Step::Drop],
    leaving: Leaving [Step::Commit, Step::Part, Step::Told, Step::Keys, Step::Drop],
}

// notes/engine.md, Transactions and rollback: what is committed between `stage` and `land` is read at once, and
// no event of it is sent before it is durable; a landing that fails, or comes on a node closed since, sends none
// and leaves nothing of any of it.
#[test]
fn staged_commits_land_whole_and_are_told_only_then() {
    let mut p = Nodes::new(1, 4).peers.remove(0);
    let me = p.engine.root();
    let fired = ak("t:sig~0");
    let mut m = Mutation::new();
    m.set(me, &ct::RETENTION, &ct::RetentionSetting { default: Some(ct::RetentionEntry { history: Some(osis_schema::History::Forever), ..Default::default() }), ..Default::default() }).unwrap();
    m.set(me, &REG, &s("before")).unwrap();
    p.commit(m).unwrap();
    p.engine.hear_fires();
    let writes = |p: &Peer| p.backend.faults().writes();
    for (fails, closed) in [(false, false), (true, false), (true, true)] {
        p.drain_events();
        p.engine.stage();
        let at = writes(&p);
        let staged = ["one", "two"].map(|v| {
            let mut m = Mutation::new();
            m.set(me, &REG, &s(v)).unwrap().set(me, &fired, &s(v)).unwrap();
            p.commit(m).unwrap().unwrap()
        });
        assert_eq!(p.engine.get(&me, &REG.name()).unwrap(), Some(s("two")));
        assert_eq!((writes(&p), p.drain_events()), (at, Vec::new()), "nothing written, nothing told");
        match closed {
            true => p.engine.close(&"a test"),
            false if fails => p.backend.faults().at(0, Fault::Fail),
            false => {}
        }
        assert_eq!((p.engine.land().is_err(), p.engine.closed()), (fails, fails));
        assert_eq!(p.drain_events().is_empty(), fails);
        p.backend.faults().revive();
        p.restart(1).unwrap();
        p.engine.hear_fires();
        for c in staged {
            assert_eq!(p.engine.commit_ids().contains(&c), !fails, "fails {fails}");
        }
        assert_eq!(p.engine.get(&me, &REG.name()).unwrap(), Some(s("two")), "the first time's");
    }
}

// notes/architecture.md §3: no panics on data. A bit flipped in any row, its key or its value, or in the
// root: the node fails to open, or reads what was written, or says it cannot.
#[test]
fn a_flipped_bit_never_reads_as_something_else() {
    use osis_store::{Backend, MemoryBackend, RootStorage, WriteBatch};
    let mut w = Nodes::new(1, 4).peers.remove(0);
    let me = w.engine.root();
    set(&mut w, me, &REG, "value").unwrap();
    let (rows, root) = (w.backend.dump(), w.root.load().unwrap().unwrap());
    let reads = |rows: &[(Vec<u8>, Vec<u8>)], root: &osis_store::RootRecord| {
        let mut batch = WriteBatch::new();
        rows.iter().for_each(|(k, v)| batch.put(k.clone(), v.clone()));
        let (mut b, mut r) = (MemoryBackend::new(), osis_store::MemoryRoot::new());
        b.commit(batch).unwrap();
        r.store(root).unwrap();
        let clock = std::sync::Arc::new(osis_base::ManualClock::new(T0));
        crate::common::peer::open(&b, &r, StoreConfig::default(), clock, 1)?.get(&me, &REG.name())
    };
    assert_eq!(reads(&rows, &root).unwrap(), Some(s("value")));
    let mut caught = 0;
    for i in 0..300 {
        let (mut rows, mut root) = (rows.clone(), root.clone());
        let flip = |x: &mut [u8]| {
            let at = i * 31 % x.len();
            x[at] ^= 1 << (i % 8);
        };
        let at = i % (rows.len() + 1);
        match rows.get_mut(at) {
            Some((k, v)) if !v.is_empty() => flip(if i % 4 == 0 { k } else { v }),
            Some(_) => continue,
            None => {
                let mut k = *root.key.expose();
                flip(&mut k);
                root.key = osis_crypto::Secret32::from_bytes(k);
            }
        }
        match reads(&rows, &root) {
            Ok(Some(v)) => assert_eq!(v, s("value"), "flip {i}"),
            _ => caught += 1,
        }
    }
    assert!(caught > 100, "{caught}");
}

// spec/crdt.md §2.1: two nodes running from copies of one store are two sessions: both write one aspect, no
// commit is void, and each has the other's.
#[test]
fn two_live_copies_of_one_store_converge() {
    let mut a = Nodes::new(1, 4).peers.remove(0);
    let me = a.engine.root();
    set(&mut a, me, &REG, "before").unwrap();
    let mut b = a.fork(1).unwrap();
    let mut made = [Vec::new(), Vec::new()];
    for i in 0..3 {
        for (n, p) in [&mut a, &mut b].into_iter().enumerate() {
            p.clock.advance(5 + n as u64);
            let c = set(p, me, &REG, &format!("{n} {i}")).unwrap().unwrap();
            made[n].push(p.engine.package(&c).unwrap().unwrap());
        }
    }
    for (p, others) in [(&mut a, &made[1]), (&mut b, &made[0])] {
        for x in others {
            p.receive(x).unwrap();
        }
    }
    for p in [&mut a, &mut b] {
        assert_eq!(p.engine.get(&me, &REG.name()).unwrap(), Some(s("1 2")));
        assert!(p.engine.core.ix.void.is_empty());
    }
}

// notes/local-store.md, Failed reads: a node's own commits are told to sync whole though a read failed as they were followed
#[test]
fn an_own_commit_is_followed_after_a_failed_read() {
    use osis_engine::sync::Unit;
    let cold = StoreConfig { node_cache: 1, unit_cache_bytes: 0, ..StoreConfig::default() };
    let mut p = Nodes::with(1, 6, cold).peers.remove(0);
    let me = p.engine.node_actor();
    let mut m = Mutation::new();
    let (t, x) = (p.engine.new_thing(&mut m, me), p.engine.new_thing(&mut m, me));
    p.commit(m).unwrap();
    let u = Unit::Thing(t);
    // its kept unit's scope is read anew as a strong comes to it
    p.engine.set_kept_at_readers(t, true).unwrap();
    p.engine.own_commits(&u).unwrap();
    let mut failed = 0;
    for n in 1..40 {
        let mut p = p.copy().unwrap();
        let mut m = Mutation::new();
        m.op(t, &ak("t:refs.0"), PathOp { path: vec![], op: Op::Add(Value::Strong(x)) }).unwrap();
        let c = p.commit(m).unwrap().unwrap();
        let f = p.backend.faults().clone();
        f.fail_read(n, false);
        let r = p.engine.own_commits(&u);
        f.fail_read(0, false);
        failed += u32::from(r.is_err());
        assert!(!p.engine.closed());
        assert!(p.engine.own_commits(&u).unwrap().contains(&c), "read {n} failed, {r:?}");
    }
    assert!(failed > 0, "no read failed");
}

// notes/local-store.md, Failed reads: a state whose pages were read in part as the store failed is not taken for whole by what
// is written next, whichever read it was.
#[test]
fn a_state_half_read_loses_nothing() {
    let cold = StoreConfig { node_cache: 1, unit_cache_bytes: 0, ..StoreConfig::default() };
    let mut p = Nodes::with(1, 6, cold).peers.remove(0);
    let who = p.engine.node_actor();
    let mut m = Mutation::new();
    let t = p.engine.new_thing(&mut m, who);
    let text = |i: i64| Value::Str(format!("{i} {}", "v".repeat(60)));
    let all = [("t:map.0", Value::Map((0..400).map(|i| (Value::Int(i), text(i))).collect())), ("t:list.0", Value::List((0..400).map(text).collect()))];
    for (on, had) in &all {
        m.set(t, &ak(on), had).unwrap();
    }
    p.commit(m).unwrap();
    let faults = p.backend.faults().clone();
    for (on, had) in &all {
        // what it holds already, so it reads all there is and writes nothing
        let again = |p: &mut Peer| {
            let mut m = Mutation::new();
            m.set(t, &ak(on), had).unwrap();
            p.engine.commit(m)
        };
        let mut failed = 0;
        for n in 1.. {
            p.engine.forget_cached(&t, &ak(on));
            faults.fail_read(n, false);
            let r = again(&mut p);
            faults.fail_read(0, false);
            assert_eq!(again(&mut p).unwrap(), None, "{on}: some of it seems missing after read {n} failed");
            if r.is_ok() {
                break;
            }
            failed += 1;
        }
        assert!(failed > 5, "{on}: {failed} reads failed");
    }
}

// notes/local-store.md, Failed reads: what an undo finds the writes before it by, read in part as the store failed, is not taken
// for all there is: the undo writes back what stood before, not what stood earlier, whichever read it was.
#[test]
fn an_undo_after_a_failed_read_finds_every_write_before_it() {
    let cold = StoreConfig { node_cache: 1, unit_cache_bytes: 0, ..StoreConfig::default() };
    let mut p = Nodes::with(1, 6, cold).peers.remove(0);
    let who = p.engine.node_actor();
    let mut m = Mutation::new();
    let t = p.engine.new_thing(&mut m, who);
    let forever = ct::RetentionEntry { history: Some(osis_schema::History::Forever), ..Default::default() };
    m.set(t, &ct::RETENTION, &ct::RetentionSetting { default: Some(forever), ..Default::default() }).unwrap();
    p.commit(m).unwrap();
    let text = |x: &str| Value::Str(x.into());
    let sets: Vec<CommitId> = ["one", "two", "three", "four"].map(|x| {
        p.clock.advance(1_000);
        let mut m = Mutation::new();
        m.op(t, &ak("t:big.0"), PathOp { path: vec![PathSeg::Key(text("k"))], op: Op::Set(text(x)) }).unwrap();
        p.commit(m).unwrap().unwrap()
    }).into();
    let mut failed = 0;
    for n in 1.. {
        let mut q = p.copy().unwrap();
        q.restart(n).unwrap();
        let faults = q.backend.faults().clone();
        faults.fail_read(n, false);
        let r = q.engine.check_revertible(&sets[3]);
        faults.fail_read(0, false);
        q.clock.advance(1_000);
        q.engine.revert(&sets[3]).unwrap().unwrap();
        assert_eq!(q.engine.get(&t, &ak("t:big.0")).unwrap(), Some(Value::Map([(text("k"), text("three"))].into())), "after read {n} failed");
        if r.is_ok() {
            break;
        }
        failed += 1;
    }
    assert!(failed > 3, "{failed} reads failed");
}
