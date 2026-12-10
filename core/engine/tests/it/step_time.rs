//! A step judges at one time (notes/engine.md, The time inside a judgement): engine flows under
//! a clock that moves at every reading.

use crate::common::*;
use osis_base::{CommitId, Role, Tid, Time, Value};
use osis_engine::local_peer::LocalPeer;
use osis_engine::Mutation;
use osis_schema::core_types as ct;

/// What node-sync does with `c`'s covered parts: asks which drop (`covered_drops`), then drops
/// each (`drop_body`), which judges again in a step of its own.
fn drop_covered(lp: &mut LocalPeer, i: usize, c: &CommitId) -> usize {
    let e = &mut lp.peers[i].engine;
    let parts = e.covered_drops(c).unwrap();
    for (t, a) in &parts {
        e.drop_body(c, t, a).unwrap();
    }
    parts.len()
}

/// Every peer runs what is due.
fn tick_all(lp: &mut LocalPeer) {
    for i in 0..lp.peers.len() {
        lp.peers[i].tick().unwrap();
    }
}

// spec: none (internal: notes/engine.md, The time inside a judgement): every rule in a step judges and stamps at the
// time the step began (`Core::now`), never the wall clock as it moves on, so no flow refuses its
// own act or disagrees with the verdict judging it, however far the clock moves between two
// readings. Every peer's clock moves 1 ms at each reading (a busy box), through writes and
// replaces dropped as covered (no history: undated; purge on replace; kept a day), an expiring
// write and an ephemeral one, an undo, a timed grant and its end, a removal (its rotation), a
// destruction, timers past each and compaction; each act must succeed, the peers read alike, and
// the end checks at each engine's drop pass.
#[test]
fn engine_flows_judge_at_one_time_under_a_moving_clock() {
    let mut lp = net(3, 0);
    lp.ticking(1);
    let ps: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
    let t = new_thing(&mut lp, 0);
    let until = Time(lp.peers[0].engine.wall().0 + 60_000);
    lp.peers[0].engine.grant(&t, &ps[1], &ct::Grant { until: Some(until), ..grant(Role::Write) }).unwrap();
    set_grant(&mut lp.peers[0].engine, t, ps[2], Some(grant(Role::Write)), None);
    lp.sync_all().unwrap();
    let mut written = Vec::new();
    for v in 0..3 {
        written.push(put(&mut lp, 0, t, &REG, &s(&format!("r{v}"))));
        written.push(put(&mut lp, 1, t, &GONE, &s(&format!("g{v}"))));
        written.push(put(&mut lp, 2, t, &KEPT, &s(&format!("k{v}"))));
    }
    let mut m = Mutation::new();
    m.set(t, &BRIEF, &s("brief")).unwrap();
    m.expires(t, &BRIEF, Time(lp.peers[0].engine.wall().0 + 30_000)).unwrap();
    lp.peers[0].commit(m).unwrap();
    let mut m = Mutation::new();
    m.set(t, &LOG, &Value::List(vec![s("e")])).unwrap();
    m.expires(t, &LOG, Time(lp.peers[1].engine.wall().0 + 30_000)).unwrap();
    lp.peers[1].engine.write(m).unwrap();
    lp.sync_all().unwrap();
    let undone = written[written.len() - 1];
    lp.peers[2].engine.revert(&undone).unwrap();
    lp.sync_all().unwrap();
    let dropped: usize = written.iter().map(|c| (0..3).map(|i| drop_covered(&mut lp, i, c)).sum::<usize>()).sum();
    assert!(dropped > 0, "replaced writes drop as covered");
    // past the expiries and the grant's end
    lp.advance(90_000);
    tick_all(&mut lp);
    lp.sync_all().unwrap();
    set_grant(&mut lp.peers[0].engine, t, ps[2], None, None);
    lp.sync_all().unwrap();
    tick_all(&mut lp);
    for i in 0..3 {
        lp.peers[i].engine.compactions().unwrap();
    }
    lp.sync_all().unwrap();
    let read = |lp: &mut LocalPeer, i: usize| states(&mut lp.peers[i].engine, &[t]);
    assert_eq!(read(&mut lp, 0), read(&mut lp, 1), "peers 0 and 1 read alike");
    assert!(!read(&mut lp, 0).iter().any(|(_, a, v)| *a == BRIEF.name() && v.is_some()), "the expiring write expired");
    // a destruction, and the timers past its floor
    let mut m = Mutation::new();
    let now = lp.peers[0].engine.wall();
    m.set(t, &ct::PURGE, &now).unwrap();
    m.purge(osis_commit::PurgeItem::Aspect { tid: t, ak: ct::CREATED.name() });
    lp.peers[0].commit(m).unwrap();
    lp.sync_all().unwrap();
    lp.advance(osis_base::format::ROLE_KEEP_MS + 1_000);
    tick_all(&mut lp);
    lp.sync_all().unwrap();
    assert!(!lp.peers[0].engine.knows(&t), "t destroyed");
}
