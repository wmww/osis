#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! A thing's history setting (spec/history.md §3 The setting, History, Purge on replace): what
//! is listed follows the held valid settings in any arrival order; a setting acts from its own
//! stamp; the setting itself has fixed retention and binds nothing for a writer that is no admin.

use crate::common::*;
use osis_base::{CommitId, PurgeBy, Role, Tid, Value, Time};
use osis_commit::retention::fixed_purge_by;
use osis_engine::local_peer::{LocalPeer, Package, Peer};
use osis_engine::Mutation;
use osis_schema::core_types as ct;
use osis_schema::{Codec, History};
use std::collections::BTreeSet;

const HOUR: u64 = 3_600_000;
const A: &str = "t:reg.0";

fn keep(after: u64) -> History {
    History::Keep { until: None, after: Some(after) }
}

/// Alice (0) is mint admin of D, Bob (1) writes, Carol (2) is an admin: built once
/// (`LocalPeer::cached`).
fn setup() -> (LocalPeer, Tid) {
    LocalPeer::cached("setting::setup", build_setup)
}

fn build_setup() -> (LocalPeer, Tid) {
    let mut lp = net(3, 0);
    let mut m = Mutation::new();
    let ids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
    let d = lp.peers[0].engine.new_thing(&mut m, ids[0]);
    lp.peers[0].commit(m).unwrap().unwrap();
    lp.hold(d);
    set_grant(&mut lp.peers[0].engine, d, ids[1], Some(grant(Role::Write)), None);
    set_grant(&mut lp.peers[0].engine, d, ids[2], Some(grant(Role::Admin)), None);
    // the fresh node's account, granted read on D: what it is handed of D applies (content of a
    // thing outside its node closure waits, spec/commits.md §4 Outside the node closure)
    let mut f = fresh_account();
    lp.meet(0, &mut f).unwrap();
    set_grant(&mut lp.peers[0].engine, d, f.engine.tid(), Some(grant(Role::Read)), None);
    lp.sync_all().unwrap();
    lp.advance(1_000);
    (lp, d)
}

/// The fresh node's account as `setup` grants it (seed `FRESH` at `T0`).
fn fresh_account() -> Peer {
    Peer::new(FRESH, crate::common::T0).unwrap()
}

/// Peer `i` writes `v` on `A` of `d`.
fn put(lp: &mut LocalPeer, i: usize, d: Tid, v: &str) -> CommitId {
    let mut m = Mutation::new();
    m.set(d, &ak(A), &s(v)).unwrap();
    let c = lp.peers[i].commit(m).unwrap().unwrap();
    lp.advance(1_000);
    c
}

/// Peer `i`, an admin, writes `x` on `d`.
fn set(lp: &mut LocalPeer, i: usize, d: Tid, x: &ct::RetentionSetting) -> CommitId {
    let c = set_setting(lp, i, d, x);
    lp.advance(1_000);
    c
}

fn listed(p: &mut Peer, c: &CommitId, d: Tid) -> bool {
    p.engine.listed_at(c, &[(d, ak(A))]).unwrap()
}

fn pack(lp: &mut LocalPeer, i: usize, c: &CommitId) -> Package {
    lp.peers[i].engine.package(c).unwrap().unwrap()
}

/// What every node holds before the writes under test: the thing and its roles, and the locators
/// the fresh account is told its grant by.
struct Base {
    packs: Vec<Package>,
    /// Peer 0's locators of what it granted the fresh node: what that node is told.
    told: Vec<osis_blob::Locator>,
}

fn base(lp: &mut LocalPeer) -> Base {
    let ids = lp.peers[0].engine.commit_ids();
    let mut x: Vec<(osis_base::Ts, Package)> = ids.iter().map(|c| (lp.peers[0].engine.header(c).unwrap().ts, pack(lp, 0, c))).collect();
    x.sort_by_key(|x| x.0);
    Base { packs: x.into_iter().map(|x| x.1).collect(), told: told_fresh(lp) }
}

/// Peer 0's locators of the things it granted the fresh node (`fresh_account`).
fn told_fresh(lp: &mut LocalPeer) -> Vec<osis_blob::Locator> {
    let me = fresh_account().engine.tid();
    let e = &mut lp.peers[0].engine;
    e.grants_of(&me).into_iter().filter_map(|t| e.locator(&t, Vec::new()).unwrap()).collect()
}

/// A node apart from `setup`'s (seeds 0 to 2).
const FRESH: u64 = 3;

/// A node of the account `setup` grants read on `d` (`fresh_account`), holding `d`, at wall
/// time `at`, holding `base` then `order`.
fn fresh(d: Tid, base: &Base, order: &[&Package], at: Time) -> Peer {
    let mut p = fresh_account();
    p.engine.hold(osis_base::Strong(d)).unwrap();
    for l in &base.told {
        p.engine.follow_locator(l).unwrap();
    }
    p.clock.set(at);
    for x in &base.packs {
        p.engine.ingest(&x.bytes, x.blobs.clone()).unwrap();
    }
    for x in order {
        p.engine.ingest(&x.bytes, x.blobs.clone()).unwrap();
    }
    p
}

// spec/history.md §3 The setting: `retention^.0` has ordinary retention (`admin` by default),
// is snapshotted like any aspect, is written whole and never undone
#[test]
fn setting_itself_ordinary() {
    assert_eq!(fixed_purge_by("retention^.0"), None);
    let (mut lp, d) = setup();
    let c = set(&mut lp, 0, d, &setting(&[(A, History::FOREVER)]));
    let h = lp.peers[0].engine.header(&c).unwrap();
    assert_eq!(h.aspects.iter().find(|a| a.ak.as_str() == "retention^.0").unwrap().purge_by, PurgeBy::Admin);
    assert!(lp.peers[0].engine.snapshot(&d, &ak("retention^.0")).unwrap().is_some(), "compacted as any aspect");
    // a partial write would say something else alone
    let mut m = Mutation::new();
    m.op(d, &ct::RETENTION, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(s("t:x"))], op: osis_crdt::Op::Set(ct::RetentionEntry::default().to_value()) }).unwrap();
    assert!(lp.peers[0].commit(m).is_err(), "a partial write refused");
    // an undo of it writes nothing on it
    let mut m = Mutation::new();
    m.undo(c);
    if let Ok(Some(u)) = lp.peers[0].commit(m) {
        assert!(lp.peers[0].engine.header(&u).unwrap().aspects.iter().all(|a| a.ak.as_str() != "retention^.0"));
    }
}

// spec/validity.md §2, spec/history.md §10 Invalid: a writer's setting is invalid: it goes at every node but its
// author's and keeps nothing in history; no other delta's validity depends on a setting
#[test]
fn writers_setting_keeps_nothing() {
    let (mut lp, d) = setup();
    let x = setting(&[(A, History::FOREVER)]);
    let mut m = Mutation::new();
    m.set(d, &ct::RETENTION, &x).unwrap();
    assert!(matches!(lp.peers[1].commit(m), Err(osis_engine::Error::Permission { .. })));
    let mut m = Mutation::new();
    m.set(d, &ct::RETENTION, &x).unwrap();
    let junk = lp.peers[1].engine.commit_hostile(m).unwrap().unwrap();
    lp.advance(1_000);
    let v1 = put(&mut lp, 1, d, "one");
    let v2 = put(&mut lp, 1, d, "two");
    lp.sync_all().unwrap();
    for i in [0, 2] {
        let e = &lp.peers[i].engine;
        assert_eq!(e.body_valid(&junk, &d, &ak("retention^.0")), Some(false), "peer {i}");
        assert!(!e.body_not_dropped(&junk, &d, &ak("retention^.0")), "peer {i}: gone");
        assert!(e.body_valid(&v1, &d, &ak(A)).unwrap() && e.body_valid(&v2, &d, &ak(A)).unwrap());
        assert!(!listed(&mut lp.peers[i], &v1, d), "peer {i}: no history promised");
    }
}

// spec/history.md §3 The setting: past `MAX_RETENTION_ENTRIES` or with a key that is no AK a
// delta is no setting, and a writer refuses it
#[test]
fn setting_over_its_bounds_is_none() {
    let n = osis_base::format::MAX_RETENTION_ENTRIES;
    let entry = ct::RetentionEntry { history: Some(History::FOREVER), ..Default::default() };
    let many: ct::RetentionSetting = (0..=n).map(|i| (ak(&format!("t:n{i}.0")), entry)).collect();
    let fits: ct::RetentionSetting = (0..n).map(|i| (ak(&format!("t:n{i}.0")), entry)).collect();
    assert!(ct::setting_fits(&fits) && !ct::setting_fits(&many));
    let Value::Map(mut no_ak) = setting(&[(A, History::FOREVER)]).to_value() else { panic!() };
    no_ak.insert(Value::Int(0), Value::Map([(s("t:reg"), entry.to_value())].into_iter().collect()));
    let raw = osis_schema::Aspect::<Value>::new("retention^.0", &osis_schema::CORE);
    for over in [many.to_value(), Value::Map(no_ak)] {
        assert!(ct::retention_setting(&over).is_none());
        let (mut lp, d) = setup();
        let mut m = Mutation::new();
        m.set(d, &raw, &over).unwrap();
        assert!(lp.peers[0].commit(m).is_err(), "refused");
        let mut m = Mutation::new();
        m.set(d, &raw, &over).unwrap();
        lp.peers[0].engine.commit_hostile(m).unwrap().unwrap();
        lp.advance(1_000);
        let v1 = put(&mut lp, 1, d, "one");
        put(&mut lp, 1, d, "two");
        lp.sync_all().unwrap();
        assert!(!listed(&mut lp.peers[2], &v1, d), "no setting keeps it");
    }
}

// spec/history.md §3 Timeline: the timeline (`ix.retention`) survives an open and a rebuild
#[test]
fn setting_after_reopen() {
    let (mut lp, d) = setup();
    set(&mut lp, 0, d, &setting(&[(A, keep(HOUR))]));
    let v1 = put(&mut lp, 1, d, "one");
    put(&mut lp, 1, d, "two");
    lp.sync_all().unwrap();
    let want = format!("{:?}", lp.peers[2].engine.core.ix.retention.get(&d));
    assert!(listed(&mut lp.peers[2], &v1, d));
    lp.peers[2].restart(321).unwrap();
    assert_eq!(format!("{:?}", lp.peers[2].engine.core.ix.retention.get(&d)), want);
    assert!(listed(&mut lp.peers[2], &v1, d));
    lp.peers[2].engine.rebuild_index().unwrap();
    assert_eq!(format!("{:?}", lp.peers[2].engine.core.ix.retention.get(&d)), want);
    assert!(listed(&mut lp.peers[2], &v1, d));
}

const DAY: u64 = 24 * HOUR;

// spec/history.md §3 In history: leaving history is final. A body replaced on day 1 under two days
// of history, set to forever on day 4: it left on day 3 and stays out at every node, those still
// holding it too; what is replaced under the new setting is kept. A shortening acts at once.
#[test]
fn leaving_history_is_final() {
    let (mut lp, d) = setup();
    set(&mut lp, 0, d, &setting(&[(A, keep(2 * DAY))]));
    let v1 = put(&mut lp, 1, d, "one");
    put(&mut lp, 1, d, "two");
    lp.sync_all().unwrap();
    assert!(listed(&mut lp.peers[2], &v1, d));
    lp.advance(3 * DAY);
    set(&mut lp, 0, d, &setting(&[(A, History::FOREVER)]));
    lp.sync_all().unwrap();
    for i in 0..3 {
        assert!(!listed(&mut lp.peers[i], &v1, d), "peer {i}: left on day 3, stays out");
    }
    assert!(lp.peers[2].engine.body_not_dropped(&v1, &d, &ak(A)), "a reader that held it on");
    let v3 = put(&mut lp, 1, d, "three");
    put(&mut lp, 1, d, "four");
    lp.sync_all().unwrap();
    assert!(listed(&mut lp.peers[2], &v3, d), "replaced under the new setting: kept");
    set(&mut lp, 0, d, &setting(&[]));
    lp.sync_all().unwrap();
    assert!(!listed(&mut lp.peers[2], &v3, d), "shortened: out at once");
}

// spec/history.md §3 Settings kept: a replaced setting is kept while a body replaced at the end of
// its interval could be in history, whether or not one is held. Alice holds no body replaced
// under S0, yet keeps S0 (covered by her own snapshot), so `v1`, replaced under S0 and reaching
// her later, is listed as at Bob; once nothing replaced then can be in history, S0 goes.
#[test]
fn a_setting_is_kept_for_bodies_not_held() {
    let (mut lp, d) = setup();
    let s0 = set(&mut lp, 0, d, &setting(&[(A, keep(2 * DAY))]));
    lp.sync_all().unwrap();
    let v1 = put(&mut lp, 1, d, "one");
    let v2 = put(&mut lp, 1, d, "two");
    set(&mut lp, 0, d, &setting(&[(A, keep(3 * DAY))]));
    lp.peers[0].engine.snapshot(&d, &ak("retention^.0")).unwrap().unwrap();
    lp.advance(DAY);
    let now = lp.peers[0].engine.wall();
    lp.peers[0].engine.set_now(now);
    assert!(lp.peers[0].engine.covered_drops(&s0).unwrap().is_empty(), "kept: a body replaced under it may still be in history");
    for c in [v1, v2] {
        let pk = pack(&mut lp, 1, &c);
        lp.deliver(0, &pk).unwrap();
    }
    assert!(listed(&mut lp.peers[1], &v1, d));
    assert!(listed(&mut lp.peers[0], &v1, d), "judged under S0, as at Bob");
    lp.advance(3 * DAY);
    let now = lp.peers[0].engine.wall();
    lp.peers[0].engine.set_now(now);
    assert!(!listed(&mut lp.peers[0], &v1, d));
    assert_eq!(lp.peers[0].engine.covered_drops(&s0).unwrap(), vec![(d, ak("retention^.0"))], "nothing replaced under it is in history any more");
}

// spec/history.md §3 Settings kept: settings go oldest first, so the timeline has no gap. Carol's
// S1 keeps nothing, so nothing replaced under it is in history, but Alice's older S0 (keep for
// good, uncovered) is held: S1 stays kept, else S0 would read as in force over S1's interval.
#[test]
fn settings_go_oldest_first() {
    let (mut lp, d) = setup();
    set(&mut lp, 0, d, &setting(&[(A, History::FOREVER)]));
    lp.sync_all().unwrap();
    let s1 = set(&mut lp, 2, d, &setting(&[]));
    set(&mut lp, 2, d, &setting(&[(A, History::FOREVER)]));
    lp.sync_all().unwrap();
    lp.advance(DAY);
    let now = lp.peers[0].engine.wall();
    lp.peers[0].engine.set_now(now);
    assert!(lp.peers[0].engine.part_keeps(&s1).unwrap().iter().all(|k| *k > now.0), "kept while S0 is held");
}

/// Alice and Bob hold `v1` replaced on day 1 under two days of history and Bob's snapshot covering
/// it; Carol writes forever on day 2 and only Bob hears it. On day 4 Alice drops `v1` (out of
/// history by what she holds), then hears Carol's setting. `v1` and Carol's setting.
fn heard_late() -> (LocalPeer, Tid, CommitId, Package) {
    let (mut lp, d) = setup();
    set(&mut lp, 0, d, &setting(&[(A, keep(2 * DAY))]));
    lp.sync_all().unwrap();
    let v1 = put(&mut lp, 1, d, "one");
    let v2 = put(&mut lp, 1, d, "two");
    let snap = lp.peers[1].engine.snapshot(&d, &ak(A)).unwrap().unwrap();
    for c in [v1, v2, snap] {
        let pk = pack(&mut lp, 1, &c);
        lp.deliver(0, &pk).unwrap();
    }
    lp.advance(DAY);
    let x = set(&mut lp, 2, d, &setting(&[(A, History::FOREVER)]));
    let px = pack(&mut lp, 2, &x);
    lp.deliver(1, &px).unwrap();
    lp.advance(2 * DAY);
    let now = lp.peers[0].engine.wall();
    lp.peers[0].engine.set_now(now);
    assert_eq!(lp.peers[0].engine.covered_drops(&v1).unwrap(), vec![(d, ak(A))], "out of history at Alice");
    lp.peers[0].engine.drop_body(&v1, &d, &ak(A)).unwrap();
    lp.deliver(0, &px).unwrap();
    (lp, d, v1, px)
}

// spec/history.md §4 Fetched back: a setting stamped before a body left history, heard after a
// node dropped it, puts it back: the node counts it missing and fetches it from a holder, and lists
// it on arrival as the holder does
#[test]
fn a_setting_heard_late_fetches_back_what_it_keeps() {
    let (mut lp, d, v1, _) = heard_late();
    let ai = lp.peers[0].engine.header(&v1).unwrap().aspects.iter().position(|a| a.ak == ak(A)).unwrap();
    assert!(lp.peers[0].engine.core.ix.commits.get(&v1).unwrap().missing(ai), "back in history: missing");
    assert!(listed(&mut lp.peers[1], &v1, d), "Bob, who heard it in time, keeps it");
    lp.sync(1, 0).unwrap();
    assert!(lp.peers[0].engine.body_not_dropped(&v1, &d, &ak(A)), "fetched back");
    assert!(listed(&mut lp.peers[0], &v1, d), "listed as at Bob");
}

// spec/history.md §4 Not held: a body counted missing to be fetched back has no date, so it is
// bound as if replaced now: the cover that dropped it drops it no more before it arrives
#[test]
fn a_body_fetched_back_does_not_drop_before_it_arrives() {
    let (mut lp, d, v1, _) = heard_late();
    let ai = lp.peers[0].engine.header(&v1).unwrap().aspects.iter().position(|a| a.ak == ak(A)).unwrap();
    assert!(lp.peers[0].engine.core.ix.commits.get(&v1).unwrap().missing(ai));
    for _ in 0..2 {
        let now = lp.peers[0].engine.wall();
        lp.peers[0].engine.set_now(now);
        assert!(lp.peers[0].engine.covered_drops(&v1).unwrap().is_empty(), "no cover drops it while missing");
        lp.advance(DAY);
    }
    let _ = d;
}

// spec/history.md §4 (purge on replace cover), §4 (purge on replace drop): a setting arriving late at a
// writer holding a body it puts under purge on replace makes the writer cover it (one snapshot),
// and the body goes
#[test]
fn late_purge_on_replace_setting_makes_holders_cover() {
    let (mut lp, d) = setup();
    let x = set(&mut lp, 2, d, &setting(&[(A, History::PurgeOnReplace)]));
    let px = pack(&mut lp, 2, &x);
    let v1 = put(&mut lp, 1, d, "one");
    put(&mut lp, 1, d, "two");
    let snaps = |p: &mut Peer| p.engine.commit_ids().iter().filter(|c| p.engine.header(c).unwrap().kind == osis_commit::Kind::ContentSnapshot).count();
    assert_eq!(snaps(&mut lp.peers[1]), 0);
    assert!(lp.peers[1].engine.body_not_dropped(&v1, &d, &ak(A)), "no setting held: kept");
    lp.deliver(1, &px).unwrap();
    assert_eq!(snaps(&mut lp.peers[1]), 1, "the writer covers it");
    assert!(!lp.peers[1].engine.body_not_dropped(&v1, &d, &ak(A)), "and it goes");
    assert!(!listed(&mut lp.peers[1], &v1, d));
}

// spec/crdt.md §4.8 (When), spec/history.md §1 (Bodies and deaths): only a write lasting at least
// as long supersedes. Under purge on replace a value overwritten only by an expiring one is not
// replaced: no cover is owed for it, a later judgment owes none either (covers do not chase each
// other; after an open every held purge-on-replace aspect is judged), and the value reads again
// once the expiring one ends
#[test]
fn value_beaten_only_by_an_expiring_one_lives() {
    let (mut lp, d) = setup();
    set(&mut lp, 2, d, &setting(&[(A, History::PurgeOnReplace)]));
    lp.sync_all().unwrap();
    let snaps = |p: &mut Peer| p.engine.commit_ids().iter().filter(|c| p.engine.header(c).is_some_and(|h| h.kind == osis_commit::Kind::ContentSnapshot && h.aspects.iter().any(|x| x.ak == ak(A)))).count();
    let v1 = put(&mut lp, 1, d, "one");
    lp.sync_all().unwrap();
    let mut m = Mutation::new();
    let end = lp.peers[1].engine.wall().0 + HOUR;
    m.expires(d, &ak(A), Time(end)).unwrap();
    m.set(d, &ak(A), &s("brief")).unwrap();
    lp.peers[1].commit(m).unwrap().unwrap();
    lp.sync_all().unwrap();
    lp.advance(1_000);
    assert_eq!(snaps(&mut lp.peers[1]), 0, "nothing replaced: no cover owed");
    assert!(lp.peers[1].engine.body_not_dropped(&v1, &d, &ak(A)));
    // judged again from a fresh load: still owed none, the value still live
    for i in 0..3 {
        lp.peers[i].restart(70 + i as u64).unwrap();
        lp.peers[i].tick().unwrap();
        assert!(lp.peers[i].engine.delta_live(&v1, &d, &ak(A)).unwrap(), "peer {i}: live while beaten only by an expiring write");
    }
    lp.sync_all().unwrap();
    assert_eq!(snaps(&mut lp.peers[1]), 0);
    assert_eq!(lp.peers[0].engine.get(&d, &ak(A)).unwrap(), Some(s("brief")));
    lp.advance(2 * HOUR);
    for i in 0..3 {
        lp.peers[i].tick().unwrap();
    }
    for i in 0..3 {
        assert_eq!(lp.peers[i].engine.get(&d, &ak(A)).unwrap(), Some(s("one")), "peer {i}: back once it ends");
    }
    // control: a lasting overwrite replaces, and the writer covers it
    put(&mut lp, 1, d, "two");
    lp.sync_all().unwrap();
    assert!(!lp.peers[1].engine.body_not_dropped(&v1, &d, &ak(A)), "a lasting overwrite: under purge on replace");
}

// spec/history.md §5 (Covered), §4 (Purge on replace), spec/crdt.md §8: a cover lasts as long as what
// it covers. An expiring write outlasted by another expiring one is replaced: the writer covers
// it with one snapshot ending with it, carrying the state it died in, and it goes everywhere; no
// later judgment owes another, and reads follow both expiries, live and reloaded
#[test]
fn an_outlasted_expiring_write_drops_under_a_cover_ending_with_it() {
    let (mut lp, d) = setup();
    set(&mut lp, 2, d, &setting(&[(A, History::PurgeOnReplace)]));
    lp.sync_all().unwrap();
    let snaps = |p: &mut Peer| p.engine.commit_ids().iter().filter(|c| p.engine.header(c).is_some_and(|h| h.kind == osis_commit::Kind::ContentSnapshot && h.aspects.iter().any(|x| x.ak == ak(A)))).count();
    let brief = |lp: &mut LocalPeer, v: &str, hours: u64| {
        let mut m = Mutation::new();
        let end = lp.peers[1].engine.wall().0 + hours * HOUR;
        m.expires(d, &ak(A), Time(end)).unwrap();
        m.set(d, &ak(A), &s(v)).unwrap();
        lp.peers[1].commit(m).unwrap().unwrap()
    };
    let one = put(&mut lp, 1, d, "one");
    lp.sync_all().unwrap();
    let x1 = brief(&mut lp, "first", 1);
    lp.sync_all().unwrap();
    lp.advance(1_000);
    assert_eq!(snaps(&mut lp.peers[1]), 0, "beaten only by an expiring write: nothing replaced");
    brief(&mut lp, "second", 2);
    assert_eq!(snaps(&mut lp.peers[1]), 1, "one cover, ending with what it covers");
    assert!(!lp.peers[1].engine.body_not_dropped(&x1, &d, &ak(A)), "the writer drops it at once");
    // every writer holding both may cover it (duplicates are harmless); then no round owes more
    lp.sync_all().unwrap();
    let after: Vec<usize> = (0..3).map(|i| snaps(&mut lp.peers[i])).collect();
    assert!(after.iter().all(|n| *n <= 3), "{after:?}");
    for _ in 0..3 {
        for i in 0..3 {
            lp.peers[i].tick().unwrap();
        }
        lp.sync_all().unwrap();
        assert_eq!((0..3).map(|i| snaps(&mut lp.peers[i])).collect::<Vec<_>>(), after, "no cover owed again");
    }
    for i in 0..3 {
        assert!(!lp.peers[i].engine.body_not_dropped(&x1, &d, &ak(A)), "peer {i}: gone under the writer's cover");
        assert!(lp.peers[i].engine.body_not_dropped(&one, &d, &ak(A)), "peer {i}: the lasting value is no expiring cover's");
    }
    let reads = |lp: &mut LocalPeer, v: &str, at: &str| {
        for i in 0..3 {
            lp.peers[i].tick().unwrap();
            assert_eq!(lp.peers[i].engine.get(&d, &ak(A)).unwrap(), Some(s(v)), "peer {i} {at}");
        }
        lp.peers[0].restart(80).unwrap();
        assert_eq!(lp.peers[0].engine.get(&d, &ak(A)).unwrap(), Some(s(v)), "{at}, loaded fresh");
    };
    reads(&mut lp, "second", "before either ends");
    lp.advance(HOUR + 30 * 60_000);
    reads(&mut lp, "second", "past the first's expiry");
    assert_eq!(snaps(&mut lp.peers[1]), after[1], "no cover owed at its end");
    lp.advance(HOUR);
    reads(&mut lp, "one", "past both");
    lp.sync_all().unwrap();
    assert_eq!(snaps(&mut lp.peers[1]), after[1]);
}

// spec/history.md §5 (Covered), §4 (Purge on replace), spec/crdt.md §4.8, §8: covers end with what
// they cover, whatever the shape. Three writers on clocks minutes apart write a record's two
// fields with lasting and expiring writes of many lifetimes: writes partly overwritten, outlasted,
// outlasting, concurrent, covers carrying writes later overwritten. After every write and
// hourly until all have ended: sync settles (a second round writes nothing), every
// node reads what the history reads by its own clock (live, and loaded fresh hourly), and every replaced
// body is gone at every node (no write lasting at least as long supersedes it: kept)
#[test]
fn covers_settle_over_mixed_lifetimes_and_skewed_clocks() {
    const REC: &str = "t:rec.0";
    let (mut lp, d) = setup();
    set(&mut lp, 0, d, &setting(&[(REC, History::PurgeOnReplace)]));
    lp.sync_all().unwrap();
    lp.peers[0].clock.advance(5 * 60_000);
    lp.peers[1].clock.advance(2 * 60_000);
    let k = ak(REC);
    let snaps = |p: &mut Peer| p.engine.commit_ids().iter().filter(|c| p.engine.header(c).is_some_and(|h| h.kind == osis_commit::Kind::ContentSnapshot && h.aspects.iter().any(|x| x.ak == k))).count();
    // (commit, fields written)
    let mut writes: Vec<(CommitId, Vec<u64>)> = Vec::new();
    let write = |lp: &mut LocalPeer, writes: &mut Vec<(CommitId, Vec<u64>)>, i: usize, fs: &[(u64, Value)], mins: Option<u64>| {
        let mut m = Mutation::new();
        if let Some(x) = mins {
            let end = lp.peers[i].engine.wall().0 + x * 60_000;
            m.expires(d, &k, Time(end)).unwrap();
        }
        for (f, v) in fs {
            m.op(d, &k, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Field(*f)], op: osis_crdt::Op::Set(v.clone()) }).unwrap();
        }
        let c = lp.peers[i].commit(m).unwrap().unwrap();
        writes.push((c, fs.iter().map(|x| x.0).collect()));
        lp.advance(1_000);
    };
    // settles, reads as the history, replaced bodies gone everywhere
    let check = |lp: &mut LocalPeer, writes: &[(CommitId, Vec<u64>)], at: &str, reload: bool| {
        for i in 0..3 {
            lp.peers[i].tick().unwrap();
        }
        lp.sync_all().unwrap();
        let counts = |lp: &mut LocalPeer| (0..3).map(|i| (snaps(&mut lp.peers[i]), lp.peers[i].engine.commit_ids().len())).collect::<Vec<_>>();
        let settled = counts(lp);
        for i in 0..3 {
            lp.peers[i].tick().unwrap();
        }
        lp.sync_all().unwrap();
        assert_eq!(counts(lp), settled, "{at}: a second round owes nothing");
        let meta: Vec<(CommitId, Vec<u64>, osis_base::Ts, Option<u64>)> = writes.iter().map(|(c, fs)| {
            let h = lp.peers[2].engine.header(c).unwrap();
            (*c, fs.clone(), h.ts, h.expires)
        }).collect();
        let lasts = |e: Option<u64>| e.unwrap_or(u64::MAX);
        let live: usize = meta.iter().filter_map(|x| x.3).collect::<BTreeSet<_>>().len();
        for i in 0..3 {
            let now = lp.peers[i].engine.wall().0;
            let alive = |e: Option<u64>| e.is_none_or(|e| e > now);
            let field = |f: u64| meta.iter().filter(|x| x.1.contains(&f) && alive(x.3)).max_by_key(|x| x.2).map(|x| x.0);
            let mut want = std::collections::BTreeMap::new();
            for f in [0u64, 1] {
                let c = field(f).unwrap();
                let pos = writes.iter().position(|x| x.0 == c).unwrap();
                want.insert(Value::Int(f as i64), values(pos, f));
            }
            assert_eq!(lp.peers[i].engine.get(&d, &k).unwrap(), Some(Value::Map(want.clone().into_iter().collect())), "{at}: peer {i} reads the history");
            for (c, fs, ts, e) in &meta {
                let replaced = alive(*e) && meta.iter().any(|y| y.2 > *ts && y.1.iter().any(|f| fs.contains(f)) && lasts(y.3) >= lasts(*e));
                // a body dropped before it reached a node is never held there
                let m = lp.peers[i].engine.core.ix.commits.get(c).unwrap();
                let held = m.header.aspects.iter().position(|x| x.ak == k).is_some_and(|ai| m.holds(ai));
                if replaced {
                    assert!(!held, "{at}: peer {i} holds replaced write {}", writes.iter().position(|x| x.0 == *c).unwrap());
                }
            }
            assert!(snaps(&mut lp.peers[i]) <= 3 * (live + 1), "{at}: peer {i} holds {} snapshots", snaps(&mut lp.peers[i]));
            if reload && i == 2 {
                lp.peers[2].restart(90 + now % 7).unwrap();
                assert_eq!(lp.peers[2].engine.get(&d, &k).unwrap(), Some(Value::Map(want.into_iter().collect())), "{at}: loaded fresh");
            }
        }
    };
    // what write `pos` writes on field `f`
    fn values(pos: usize, f: u64) -> Value {
        if f == 0 { s(&format!("v{pos}")) } else { Value::Int(pos as i64) }
    }
    let plan: &[(usize, &[u64], Option<u64>, bool)] = &[
        (1, &[0, 1], None, true),
        (1, &[0], Some(120), true),
        (0, &[1], Some(180), true),
        (1, &[0, 1], Some(60), true),
        (0, &[1], Some(240), true),
        // concurrent: two writers before a sync (the fast clock stamps later)
        (2, &[0], Some(60), false),
        (0, &[0], Some(180), true),
        (0, &[1], None, true),
        (1, &[0], Some(120), true),
        (2, &[1], Some(120), false),
        (0, &[0, 1], Some(60), true),
        (1, &[1], Some(300), true),
        (2, &[0], Some(30), true),
    ];
    for (n, (i, fs, mins, sync)) in plan.iter().enumerate() {
        let fv: Vec<(u64, Value)> = fs.iter().map(|f| (*f, values(writes.len(), *f))).collect();
        write(&mut lp, &mut writes, *i, &fv, *mins);
        if *sync {
            check(&mut lp, &writes, &format!("after write {n}"), false);
        }
    }
    lp.advance(15 * 60_000);
    for step in 0..6 {
        check(&mut lp, &writes, &format!("hour {step}"), true);
        lp.advance(60 * 60_000);
    }
}

// spec/history.md §3 Purge on replace: under a keep after purge on replace, what was written
// before the keep is under purge on replace when replaced, at every node; what is written after
// it is kept
#[test]
fn purge_then_keep_keeps_what_is_written_after() {
    let (mut lp, d) = setup();
    set(&mut lp, 0, d, &setting(&[(A, History::PurgeOnReplace)]));
    let v0 = put(&mut lp, 0, d, "zero");
    lp.advance(1_000);
    set(&mut lp, 0, d, &setting(&[(A, History::FOREVER)]));
    lp.advance(1_000);
    let v1 = put(&mut lp, 0, d, "one");
    put(&mut lp, 0, d, "two");
    lp.sync_all().unwrap();
    for i in 0..3 {
        assert!(!listed(&mut lp.peers[i], &v0, d), "peer {i}: written before the keep");
        assert!(listed(&mut lp.peers[i], &v1, d), "peer {i}: written after it");
    }
    assert!(!lp.peers[0].engine.body_not_dropped(&v0, &d, &ak(A)), "the writer covered it");
}

// spec/history.md §3 Purge on replace: settings are in force by whole `ts`, so content written in
// the same ms as the keep, before it, is under purge on replace too, at every node
#[test]
fn written_in_the_keeps_own_ms_before_it_is_under_purge() {
    let (mut lp, d) = setup();
    set(&mut lp, 0, d, &setting(&[(A, History::PurgeOnReplace)]));
    let mut m = Mutation::new();
    m.set(d, &ak(A), &s("zero")).unwrap();
    let v0 = lp.peers[0].commit(m).unwrap().unwrap();
    let k = set(&mut lp, 0, d, &setting(&[(A, History::FOREVER)]));
    let (h0, hk) = (lp.peers[0].engine.header(&v0).unwrap().ts, lp.peers[0].engine.header(&k).unwrap().ts);
    assert!(h0.wall_ms() == hk.wall_ms() && h0 < hk, "one ms, the write first");
    put(&mut lp, 0, d, "one");
    lp.sync_all().unwrap();
    for i in 0..3 {
        assert!(!listed(&mut lp.peers[i], &v0, d), "peer {i}: written before the keep");
    }
}

// spec/history.md §3 Purge on replace: concurrent admins. Alice turns purge on replace on; Carol,
// not holding it, writes a keep. A node holding both, in either order, lists no content written
// under Alice's setting; what is written after the keep it lists. A node holding the keep alone
// lists what was replaced after the keep, written under the purge or not.
#[test]
fn concurrent_admins_keep_purge_on_replace() {
    let (mut lp, d) = setup();
    let base = base(&mut lp);
    let p = set(&mut lp, 0, d, &setting(&[(A, History::PurgeOnReplace)]));
    let v0 = put(&mut lp, 1, d, "zero");
    let v1 = put(&mut lp, 1, d, "one");
    let k = set(&mut lp, 2, d, &setting(&[(A, History::FOREVER)]));
    let v2 = put(&mut lp, 1, d, "two");
    let v3 = put(&mut lp, 1, d, "three");
    let pk: Vec<Package> = [(0, &p), (1, &v0), (1, &v1), (2, &k), (1, &v2), (1, &v3)].into_iter().map(|(i, c)| pack(&mut lp, i, c)).collect();
    let rest = [&pk[1], &pk[2], &pk[4], &pk[5]];
    let now = lp.peers[0].engine.wall();
    let mut alone = fresh(d, &base, &[&pk[3], rest[0], rest[1], rest[2], rest[3]], now);
    assert!(!listed(&mut alone, &v0, d), "replaced before every setting it holds: under none");
    assert!(listed(&mut alone, &v1, d), "replaced after the keep: that node never heard of the purge");
    for order in [[&pk[0], &pk[3]], [&pk[3], &pk[0]]] {
        let mut n = fresh(d, &base, &[order[0], order[1], rest[0], rest[1], rest[2], rest[3]], now);
        assert!(!listed(&mut n, &v0, d), "replaced under purge on replace");
        assert!(listed(&mut n, &v2, d), "written after the keep");
        assert!(!listed(&mut n, &v1, d), "written under purge on replace");
    }
}

// spec/history.md §4 Purge on replace: content replaced under purge on replace is never listed,
// even when its replacing write is stamped ahead of the node's clock (within drift)
#[test]
fn purge_on_replace_never_listed_ahead_of_the_clock() {
    let (mut lp, d) = setup();
    let base = base(&mut lp);
    // a keep before it: the timeline dates its bodies
    let k = set(&mut lp, 0, d, &setting(&[(A, keep(10 * HOUR))]));
    let x = set(&mut lp, 0, d, &setting(&[(A, History::PurgeOnReplace)]));
    let v1 = put(&mut lp, 1, d, "one");
    let v2 = put(&mut lp, 1, d, "two");
    let pks = [pack(&mut lp, 0, &k), pack(&mut lp, 0, &x), pack(&mut lp, 1, &v1), pack(&mut lp, 1, &v2)];
    // half an hour behind the writer
    let at = Time(lp.peers[0].engine.wall().0 - HOUR / 2);
    let mut p = fresh(d, &base, &[&pks[0], &pks[1], &pks[2], &pks[3]], at);
    assert!(p.engine.body_not_dropped(&v1, &d, &ak(A)), "a reader holds it until a writer covers it");
    assert!(!listed(&mut p, &v1, d), "never history");
}

// spec/history.md §4 Keep bounds (a body leaves history no earlier than replaced): a part replaced ahead of a reader's clock is bounded by its
// replacement until the clock reaches it; a value reading the bound is due again then, by time
// alone.
#[test]
fn a_replacement_ahead_of_the_clock_bounds_until_reached() {
    let (mut lp, d) = setup();
    let base = base(&mut lp);
    // v1 written under purge on replace, replaced after the keep: under purge on replace, out at
    // its replacement, but dated (a setting keeps history)
    let x = set(&mut lp, 0, d, &setting(&[(A, History::PurgeOnReplace)]));
    let v1 = put(&mut lp, 1, d, "one");
    lp.advance(1_000);
    let k = set(&mut lp, 0, d, &setting(&[(A, keep(10 * HOUR))]));
    lp.advance(1_000);
    let v2 = put(&mut lp, 1, d, "two");
    let pks = [pack(&mut lp, 0, &x), pack(&mut lp, 1, &v1), pack(&mut lp, 0, &k), pack(&mut lp, 1, &v2)];
    let at = Time(lp.peers[0].engine.wall().0 - HOUR / 2);
    let mut p = fresh(d, &base, &[&pks[0], &pks[1], &pks[2], &pks[3]], at);
    let r = p.engine.header(&v2).unwrap().ts.wall_ms().0;
    let mut fx: osis_base::memo::Effects<(), Vec<u64>> = osis_base::memo::Effects::new("test keeps");
    fx.want(());
    let (_, first) = fx.settle(&(), || p.engine.part_keeps(&v1).unwrap()).unwrap();
    assert_eq!(first, vec![r], "bounded by its replacement ahead of the clock");
    p.clock.advance(HOUR);
    let now = p.engine.wall();
    p.engine.set_now(now);
    assert_eq!(fx.due(), vec![()], "the clock passing the replacement moves it");
    let (_, after) = fx.settle(&(), || p.engine.part_keeps(&v1).unwrap()).unwrap();
    assert!(after.iter().all(|b| *b < r), "{after:?}");
}

// spec/history.md §4 Dated per delta: each part of a body is dated by its own
// writes and kept by its own aspect's setting alone. One commit writes the register (kept an
// hour) and another aspect (no history). Replacing only the other aspect dates nothing: the kept
// part is current, kept while live, and the unkept part has no bound; spec/history.md §13 Listed
// parts: the unkept part is not listed (current by its own writes only). Replacing the kept part
// then keeps that part an hour from its own replacement, and the other part none.
#[test]
fn a_part_keeps_by_its_own_aspect() {
    for (kept, other) in [("t:b.0", "t:a.0"), ("t:a.0", "t:b.0")] {
        let (mut lp, d) = setup();
        set(&mut lp, 0, d, &setting(&[(kept, keep(HOUR))]));
        lp.sync_all().unwrap();
        let mut m = Mutation::new();
        m.set(d, &ak(kept), &s("k")).unwrap();
        m.set(d, &ak(other), &s("x")).unwrap();
        let c = lp.peers[1].commit(m).unwrap().unwrap();
        lp.advance(1_000);
        let live = |e: &mut osis_engine::Engine| e.header(&c).unwrap().aspects.iter().map(|a| if a.ak == ak(kept) { u64::MAX } else { 0 }).collect::<Vec<_>>();
        let want = live(&mut lp.peers[1].engine);
        assert_eq!(lp.peers[1].engine.part_keeps(&c).unwrap(), want, "{kept}: the kept part kept while live, the other none");
        let mut m = Mutation::new();
        m.set(d, &ak(other), &s("y")).unwrap();
        lp.peers[1].commit(m).unwrap().unwrap();
        lp.advance(1_000);
        let e = &mut lp.peers[1].engine;
        assert_eq!(e.part_keeps(&c).unwrap(), want, "{kept}: the other aspect's death dates no kept part");
        assert_eq!(e.replaced_at(&c, &d, &ak(other)).unwrap(), None, "{kept}: no history on the other aspect");
        assert!(e.delta_live(&c, &d, &ak(kept)).unwrap(), "{kept}: the kept part is current");
        // listing is per part: the kept part's live write keeps no other part listed
        assert!(e.listed_at(&c, &[(d, ak(kept))]).unwrap(), "{kept}: the current part listed");
        assert!(!e.listed_at(&c, &[(d, ak(other))]).unwrap(), "{kept}: the replaced unkept part not listed");
        let mut m = Mutation::new();
        m.set(d, &ak(kept), &s("l")).unwrap();
        lp.peers[1].commit(m).unwrap().unwrap();
        let r = lp.peers[1].engine.wall().0;
        lp.advance(1_000);
        let e = &mut lp.peers[1].engine;
        assert_eq!((part_keep(e, &c, &d, &ak(kept)), part_keep(e, &c, &d, &ak(other))), (r + HOUR, 0), "{kept}: kept by its own replacement alone");
    }
}

// spec/history.md §4 Purge on replace, spec/history.md §4 (purge on replace drop): every node
// holding it drops the body once it holds the cover; §4 Keep bounds (each delta kept by its
// own aspect's setting alone): one commit writes a kept aspect and a purge-on-replace one in one
// body; replacing both, the writer covers the purge-on-replace part and it goes at once at every
// node holding it, while the kept part stays an hour from its own replacement.
#[test]
fn purge_on_replace_part_goes_whatever_its_commit_keeps() {
    let (kept, gone) = ("t:a.0", "t:b.0");
    let (mut lp, d) = setup();
    set(&mut lp, 0, d, &setting(&[(kept, keep(HOUR)), (gone, History::PurgeOnReplace)]));
    lp.sync_all().unwrap();
    let both = |lp: &mut LocalPeer, v: &str| {
        let mut m = Mutation::new();
        m.set(d, &ak(kept), &s(v)).unwrap();
        m.set(d, &ak(gone), &s(v)).unwrap();
        let c = lp.peers[1].commit(m).unwrap().unwrap();
        lp.advance(1_000);
        c
    };
    let c = both(&mut lp, "one");
    lp.sync_all().unwrap();
    both(&mut lp, "two");
    let r = lp.peers[1].engine.wall().0 - 1_000;
    lp.sync_all().unwrap();
    // at the writer, and at the admins that held the whole body before the replacement came
    for (i, p) in lp.peers.iter_mut().enumerate() {
        let e = &mut p.engine;
        assert!(e.body_not_dropped(&c, &d, &ak(kept)), "node {i}: the kept part stays");
        assert_eq!(part_keep(e, &c, &d, &ak(kept)), r + HOUR, "node {i}: kept by its own replacement");
        assert!(!e.body_not_dropped(&c, &d, &ak(gone)), "node {i}: the purge-on-replace part is gone");
    }
}

// spec/history.md §3 Timeline: two admins' settings at one wall ms are ordered by key, whatever
// order they arrive in: the later by key is in force, the other for no time at all
#[test]
fn two_admins_at_one_stamp_ordered_by_key() {
    let mut seen = Vec::new();
    for keeper in [0, 2] {
        let (mut lp, d) = setup();
        let base = base(&mut lp);
        let other = 2 - keeper;
        let k = set_setting(&mut lp, keeper, d, &setting(&[(A, keep(HOUR))]));
        let n = set_setting(&mut lp, other, d, &setting(&[]));
        lp.advance(1_000);
        let (hk, hn) = (lp.peers[keeper].engine.header(&k).unwrap(), lp.peers[other].engine.header(&n).unwrap());
        assert_eq!(hk.ts.wall_ms(), hn.ts.wall_ms(), "one wall ms");
        let keeps = (hk.ts, hk.author, k) > (hn.ts, hn.author, n);
        seen.push(keeps);
        let v1 = put(&mut lp, 1, d, "one");
        let v2 = put(&mut lp, 1, d, "two");
        let pks = [pack(&mut lp, keeper, &k), pack(&mut lp, other, &n), pack(&mut lp, 1, &v1), pack(&mut lp, 1, &v2)];
        let now = lp.peers[1].engine.wall();
        for order in [[0, 1, 2, 3], [1, 0, 2, 3], [2, 3, 1, 0], [3, 0, 2, 1]] {
            let mut p = fresh(d, &base, &order.map(|i| &pks[i]), now);
            assert_eq!(listed(&mut p, &v1, d), keeps, "keeper {keeper}, {order:?}: the later by key is in force");
        }
    }
    assert!(seen.contains(&true) && seen.contains(&false), "{seen:?}");
}

// notes/engine-retention-dating.md When, spec/crdt.md §4.8 When: a write dies at its superseder's own
// stamp, read from any held body holding it. x1 is replaced by x2 and x2 by x3, each kept 10
// minutes; a snapshot taken between x2 and x3 carries x2, and x2's body drops under it once out
// of history: x1 still dies at x2's stamp, read from the snapshot, so its listing and keep stay
#[test]
fn a_covered_drop_redates_nothing() {
    let (mut lp, d) = setup();
    set(&mut lp, 0, d, &setting(&[(A, keep(10 * 60_000))]));
    let x1 = put(&mut lp, 0, d, "one");
    let x2 = put(&mut lp, 0, d, "two");
    lp.advance(1_000);
    let s = lp.peers[0].engine.snapshot(&d, &ak(A)).unwrap().unwrap();
    lp.advance(1_000);
    put(&mut lp, 0, d, "three");
    lp.advance(11 * 60_000);
    lp.peers[0].tick().unwrap();
    let e = &mut lp.peers[0].engine;
    assert!(e.body_not_dropped(&x1, &d, &ak(A)) && e.body_not_dropped(&x2, &d, &ak(A)));
    assert_eq!(e.covered(&s, &x2, &d, &ak(A)).unwrap(), Some(true));
    let keep = e.part_keeps(&x1).unwrap();
    assert!(!listed(&mut lp.peers[0], &x1, d), "out of history 10 minutes after x2");
    let e = &mut lp.peers[0].engine;
    e.drop_body(&x2, &d, &ak(A)).unwrap();
    assert!(!e.body_not_dropped(&x2, &d, &ak(A)), "x2 is out of history and covered: it drops");
    assert_eq!(e.part_keeps(&x1).unwrap(), keep, "x1's keep stays");
    assert!(!listed(&mut lp.peers[0], &x1, d), "x1 is not listed again");
}

// spec/history.md §1 (when a body was replaced): a date is a function of the held bodies, so a
// body leaving takes its superseding writes with it where no held body carries them: what it
// replaced dies at the next held superseder (`osis_crdt::Held::leave` moving the deaths its writes
// gave). x2, replaced by x3 and out of history, drops under a snapshot carrying x3 alone.
#[test]
fn a_body_leaving_redates_what_it_replaced() {
    let (mut lp, d) = setup();
    set(&mut lp, 0, d, &setting(&[(A, keep(10 * 60_000))]));
    let x1 = put(&mut lp, 0, d, "one");
    lp.advance(1_000);
    let x2 = put(&mut lp, 0, d, "two");
    lp.advance(1_000);
    let x3 = put(&mut lp, 0, d, "three");
    lp.advance(11 * 60_000);
    let e = &mut lp.peers[0].engine;
    let s = e.snapshot(&d, &ak(A)).unwrap().unwrap();
    assert_eq!(e.replaced_at(&x1, &d, &ak(A)).unwrap(), Some(e.header(&x2).unwrap().ts));
    assert_eq!(e.covered(&s, &x2, &d, &ak(A)).unwrap(), Some(true));
    e.drop_body(&x2, &d, &ak(A)).unwrap();
    assert_eq!(e.replaced_at(&x1, &d, &ak(A)).unwrap(), Some(e.header(&x3).unwrap().ts), "x1 dies at x3 once x2 is gone");
}

/// Drops, in `order`, each held body of `(d, a)` that `s` covers once its keep-at-least bound
/// allows (`Engine::drop_from` on the node's clock, as node-sync does), and checks after each
/// drop that every commit in `watch` still held is listed and kept (in history: its keep bound
/// ahead of the clock) as before (notes/engine-retention-dating.md Invariant). Returns the
/// bodies dropped.
fn drop_allowed(p: &mut Peer, d: Tid, a: &str, s: CommitId, order: &[CommitId], watch: &[CommitId]) -> Vec<CommitId> {
    let k = ak(a);
    let listed = |p: &mut Peer| -> Vec<Option<(bool, bool)>> {
        let now = p.engine.wall().0;
        watch.iter().map(|c| p.engine.body_not_dropped(c, &d, &k).then(|| (p.engine.listed_at(c, &[(d, k.clone())]).unwrap(), p.engine.part_keeps(c).unwrap().iter().any(|x| *x > now)))).collect()
    };
    let before = listed(p);
    let mut dropped = Vec::new();
    for c in order {
        let now = p.engine.wall().0;
        if !p.engine.body_not_dropped(c, &d, &k) || p.engine.drop_from(c, &d, &k).unwrap() > now || p.engine.covered(&s, c, &d, &k).unwrap() != Some(true) {
            continue;
        }
        p.engine.drop_body(c, &d, &k).unwrap();
        dropped.push(*c);
        let after = listed(p);
        assert!(after.iter().zip(&before).all(|(a, b)| a.is_none() || a == b), "{order:?}: dropping {c:?} moved a listing or keep: {before:?} to {after:?}");
    }
    dropped
}

// notes/engine-retention-dating.md When, spec/history.md §1 Bodies and deaths: a body is replaced at
// the latest death among its writes. W sets field 1; B sets fields 0 and 1; C replaces B's field
// 0 at once, X its field 1 twelve minutes later (kept 10 minutes). B stays in history from X's
// stamp, so it drops only after every dead write it alone holds has left; W, which only B's
// field 1 dated, never shows again whatever drops first (B dated at its first death dropped
// early, and W redated to X)
#[test]
fn a_body_dies_at_its_latest_death() {
    const REC: &str = "t:rec.0";
    for first in [true, false] {
        let (mut lp, d) = setup();
        let field = |lp: &mut LocalPeer, fs: &[(u64, Value)]| {
            let mut m = Mutation::new();
            for (f, v) in fs {
                m.op(d, &ak(REC), osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Field(*f)], op: osis_crdt::Op::Set(v.clone()) }).unwrap();
            }
            let c = lp.peers[0].commit(m).unwrap().unwrap();
            lp.advance(1_000);
            c
        };
        set(&mut lp, 0, d, &setting(&[(REC, keep(10 * 60_000))]));
        let w = field(&mut lp, &[(1, Value::Int(1))]);
        let b = field(&mut lp, &[(0, s("b")), (1, Value::Int(2))]);
        let c = field(&mut lp, &[(0, s("c"))]);
        lp.advance(12 * 60_000);
        let x = field(&mut lp, &[(1, Value::Int(3))]);
        let snap = lp.peers[0].engine.snapshot(&d, &ak(REC)).unwrap().unwrap();
        let rb = lp.peers[0].engine.replaced_at(&b, &d, &ak(REC)).unwrap();
        assert_eq!(rb, Some(lp.peers[0].engine.header(&x).unwrap().ts), "B at its latest death");
        let order = if first { [b, w, c] } else { [w, c, b] };
        let dropped = drop_allowed(&mut lp.peers[0], d, REC, snap, &order, &[w, b, c]);
        assert!(dropped.contains(&w) && !dropped.contains(&b), "{dropped:?}: W out of history, B in it");
    }
}

// notes/engine-retention-dating.md When, spec/crdt.md §4.8 When: a text element's creation dies at
// the earliest held delete stamped after its latest held undelete. Inserted, deleted, undeleted
// (an undo of the delete) and deleted again twelve minutes later (kept 10 minutes): the
// creation dies at the second delete, so dropping the first delete's body (out of history,
// covered) puts nothing back in history (dated at the first delete, the insert came back into
// history once that body went)
#[test]
fn text_creation_dies_at_delete_after_undelete() {
    const TX: &str = "t:text.0";
    let (mut lp, d) = setup();
    set(&mut lp, 0, d, &setting(&[(TX, keep(10 * 60_000))]));
    let op = |lp: &mut LocalPeer, op: osis_crdt::Op| {
        let mut m = Mutation::new();
        m.op(d, &TEXT, osis_crdt::PathOp { path: vec![], op }).unwrap();
        let c = lp.peers[0].commit(m).unwrap().unwrap();
        lp.advance(1_000);
        c
    };
    let ins = op(&mut lp, osis_crdt::Op::Insert { at: 0, items: vec![s("x")] });
    let del = op(&mut lp, osis_crdt::Op::Delete { at: 0, len: 1 });
    let mut m = Mutation::new();
    m.undo(del);
    let und = lp.peers[0].commit(m).unwrap().unwrap();
    lp.advance(12 * 60_000);
    let redel = op(&mut lp, osis_crdt::Op::Delete { at: 0, len: 1 });
    let e = &mut lp.peers[0].engine;
    assert_eq!(e.replaced_at(&ins, &d, &ak(TX)).unwrap(), Some(e.header(&redel).unwrap().ts), "at the delete after the undelete");
    let snap = e.snapshot(&d, &ak(TX)).unwrap().unwrap();
    let dropped = drop_allowed(&mut lp.peers[0], d, TX, snap, &[del, und, ins], &[ins, del, und]);
    assert!(dropped.contains(&del), "{dropped:?}: the first delete is out of history");
}

// spec/crdt.md §4.8 When, notes/engine-retention-dating.md Invariant: a
// valid snapshot's copy of an invalid delta's write counts as the write itself. W is replaced by
// Bob's X; snapshot B carries X; Bob is removed (X invalid, vouched by B), and W still dies at X's
// own stamp. Ten minutes on W is out of history; snapshot S covers B (no dead write: it drops at
// once) and carries X again, so with B dropped W still dies at X: no covered drop moves a listing.
#[test]
fn vouched_copy_dates_at_its_write() {
    let (mut lp, d) = setup();
    set(&mut lp, 0, d, &setting(&[(A, keep(10 * 60_000))]));
    let w = put(&mut lp, 0, d, "one");
    let x = put(&mut lp, 1, d, "two");
    lp.sync_all().unwrap();
    let b = lp.peers[0].engine.snapshot(&d, &ak(A)).unwrap().unwrap();
    lp.advance(1_000);
    let bob = lp.peers[1].engine.tid();
    set_grant(&mut lp.peers[0].engine, d, bob, None, Some(ct::Frontier::default()));
    lp.advance(1_000);
    let e = &mut lp.peers[0].engine;
    assert_eq!(e.get(&d, &ak(A)).unwrap(), Some(s("two")), "X vouched by B");
    assert_eq!(e.replaced_at(&w, &d, &ak(A)).unwrap(), Some(e.header(&x).unwrap().ts), "W dies at X, not at B");
    lp.advance(11 * 60_000);
    lp.peers[0].tick().unwrap();
    assert!(lp.peers[0].engine.body_not_dropped(&w, &d, &ak(A)) && !listed(&mut lp.peers[0], &w, d), "W held, out of history");
    let e = &mut lp.peers[0].engine;
    let s2 = e.snapshot(&d, &ak(A)).unwrap().unwrap();
    assert!(e.covered(&s2, &b, &d, &ak(A)).unwrap() == Some(true) && e.drop_from(&b, &d, &ak(A)).unwrap() <= e.wall().0);
    e.drop_body(&b, &d, &ak(A)).unwrap();
    assert_eq!(e.replaced_at(&w, &d, &ak(A)).unwrap(), Some(e.header(&x).unwrap().ts), "W still dies at X");
    assert!(!listed(&mut lp.peers[0], &w, d), "a covered drop moved W back into history");
}

/// The aspect no setting keeps in `covered_drops_move_nothing_large`, beside `A` (kept ten minutes).
const B: &str = "t:other.0";

/// What a covered drop must leave alone of held part `c` on `a` (`covered_drops_move_nothing_large`):
/// whether it is listed and its body in history, and for a body in history its keep bounds and
/// the part's replaced-at.
type Standing = (bool, bool, Option<(Vec<u64>, Option<osis_base::Ts>)>);

/// `Standing` of `c` on `a` (`None`: dropped).
fn standing(p: &mut Peer, c: &CommitId, d: Tid, a: &str) -> Option<Standing> {
    let now = p.engine.wall().0;
    if !p.engine.body_not_dropped(c, &d, &ak(a)) {
        return None;
    }
    let keeps = p.engine.part_keeps(c).unwrap();
    let kept = keeps.iter().any(|x| *x > now);
    let bound = kept.then(|| (keeps, p.engine.replaced_at(c, &d, &ak(a)).unwrap()));
    Some((p.engine.listed_at(c, &[(d, ak(a))]).unwrap(), kept, bound))
}

/// One history of `covered_drops_move_nothing_large`: writes by Alice, Bob and Carol on a register
/// `A` kept ten minutes, on `B` no setting keeps, or on both in one commit,
/// syncs, Alice's snapshots of either, and maybe Bob removed with none of his writes counting
/// (so snapshots vouch for them), at random gaps; then at a node holding all of it every part
/// some held snapshot covers and whose keep bound passed is dropped, in random order.
/// The covered drops `seed`'s history made, each checked.
fn covered_drops_history(seed: u64) -> usize {
    let mut r = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut below = |n: u64| {
        r ^= r << 13;
        r ^= r >> 7;
        r ^= r << 17;
        r % n
    };
    // one shared world, copied: the seed varies the history, not the nodes
    let (mut lp, d) = setup();
    lp.peers[0].engine.keep_bodies(true);
    // no writer answers the removal: what Bob's writes count for is what snapshots vouch for
    for i in 0..3 {
        lp.peers[i].engine.write_addenda(false);
    }
    set(&mut lp, 0, d, &setting(&[(A, keep(10 * 60_000))]));
    let bob = lp.peers[1].engine.tid();
    let mut removed = false;
    for i in 0..16 {
        match below(10) {
            0..=3 => {
                let by = [0, 1, 2][below(3) as usize];
                let on: &[&str] = [&[A][..], &[B][..], &[A, B][..]][below(3) as usize];
                if !(removed && by == 1) {
                    let mut m = Mutation::new();
                    for a in on {
                        m.set(d, &ak(a), &s(&format!("v{i}"))).unwrap();
                    }
                    lp.peers[by].commit(m).unwrap().unwrap();
                }
            }
            4 => lp.sync_all().unwrap(),
            5..=7 => {
                lp.sync_all().unwrap();
                lp.peers[0].engine.snapshot(&d, &ak([A, B][below(2) as usize])).unwrap();
            }
            8 | 9 if !removed && i >= 6 => {
                set_grant(&mut lp.peers[0].engine, d, bob, None, Some(ct::Frontier::default()));
                removed = true;
            }
            _ => {}
        }
        lp.advance(below(5 * 60_000));
    }
    lp.sync_all().unwrap();
    lp.advance(below(10 * 60_000));
    for a in [A, B] {
        lp.peers[0].engine.snapshot(&d, &ak(a)).unwrap();
    }
    // a node holding every body Alice wrote or received, dropping nothing on its own
    let mut ids: Vec<(osis_base::Ts, CommitId)> = lp.peers[0].engine.commit_ids().into_iter().map(|c| (lp.peers[0].engine.header(&c).unwrap().ts, c)).collect();
    ids.sort();
    let packs: Vec<Package> = ids.iter().filter_map(|(_, c)| lp.peers[0].engine.package(c).unwrap()).collect();
    let packs = Base { packs, told: told_fresh(&mut lp) };
    let mut p = fresh(d, &packs, &[], lp.peers[0].engine.wall());
    let p = &mut p;
    let on: Vec<(CommitId, &str)> =
        p.engine.commit_ids().into_iter().flat_map(|c| [A, B].map(|a| (c, a))).filter(|(c, a)| p.engine.header(c).is_some_and(|h| h.aspects.iter().any(|x| x.ak == ak(a)))).collect();
    let snaps: Vec<(CommitId, &str)> = on.iter().copied().filter(|(c, _)| p.engine.header(c).unwrap().kind.is_compaction()).collect();
    let before: Vec<_> = on.iter().map(|(c, a)| standing(p, c, d, a)).collect();
    let mut order = on.clone();
    for i in (1..order.len()).rev() {
        order.swap(i, below(i as u64 + 1) as usize);
    }
    let mut dropped = 0;
    for (c, a) in &order {
        let k = ak(a);
        let now = p.engine.wall().0;
        if !p.engine.body_not_dropped(c, &d, &k) || p.engine.drop_from(c, &d, &k).unwrap() > now {
            continue;
        }
        let covering = snaps.iter().any(|(s, sa)| sa == a && s != c && p.engine.body_not_dropped(s, &d, &k) && p.engine.covered(s, c, &d, &k).unwrap() == Some(true));
        if !covering || p.engine.drop_body(c, &d, &k).is_err() {
            continue;
        }
        dropped += 1;
        for ((x, xa), b) in on.iter().zip(&before) {
            let now = standing(p, x, d, xa);
            assert!(now.is_none() || now == *b, "seed {seed}: dropping {c:?} on {a} moved {x:?} on {xa}: {b:?} to {now:?}");
        }
    }
    dropped
}

// notes/engine-retention-dating.md Invariant, spec/crdt.md §4.8 When,
// spec/history.md §4 Dated per delta: random small histories on a kept and an
// unkept aspect, some commits writing both, every covered part past its
// keep bound dropped in random order; no drop moves the listing, in-history status, keep bounds
// or replaced-at of a held body in history.
/// Seeds: OSIS_COVERED_START, OSIS_COVERED_SEEDS (default 0..1000, a tenth at small size).
#[test]
#[ignore = "property"]
fn covered_drops_move_nothing_large() {
    let range = osis_base::testenv::Seeds::from_env("OSIS_COVERED_START", "OSIS_COVERED_SEEDS", osis_base::testenv::large(0..1000));
    let dropped = range.run("setting::covered_drops_move_nothing_large", covered_drops_replay, covered_drops_history);
    osis_base::testenv::reach_floor("seeds dropping a covered body", dropped.into_iter().map(|n| usize::from(n > 0)), 1, 2);
}

fn covered_drops_replay(s: u64) -> String {
    format!("OSIS_COVERED_START={s} OSIS_COVERED_SEEDS=1 cargo test -p osis-engine --test it -- --ignored --exact setting::covered_drops_move_nothing_large")
}

// spec/history.md §4 Dated per delta (notes/engine-retention-dating.md
// Invariant): W writes a kept aspect (10 minutes) and an unkept one in one
// commit; B replaces the unkept write, E replaces B fifteen minutes later. W's unkept part is
// dated by nothing (no history on its aspect), so B, also undated, drops at once under a
// snapshot and moves none of W's bounds. Dated across the commit, W was out by B's date and came
// back into history at E's.
#[test]
fn an_unkept_part_dates_no_other_part() {
    let (kept, other) = ("t:b.0", "t:a.0");
    let (mut lp, d) = setup();
    set(&mut lp, 0, d, &setting(&[(kept, keep(10 * 60_000))]));
    let write = |lp: &mut LocalPeer, fs: &[(&str, &str)]| {
        let mut m = Mutation::new();
        for (a, v) in fs {
            m.set(d, &ak(a), &s(v)).unwrap();
        }
        lp.peers[0].commit(m).unwrap().unwrap()
    };
    let w = write(&mut lp, &[(kept, "k"), (other, "x")]);
    lp.advance(1_000);
    let b = write(&mut lp, &[(other, "y")]);
    lp.advance(15 * 60_000);
    write(&mut lp, &[(other, "z")]);
    lp.advance(1_000);
    let e = &mut lp.peers[0].engine;
    e.keep_bodies(true);
    let snap = e.snapshot(&d, &ak(other)).unwrap().unwrap();
    assert!(e.covered(&snap, &b, &d, &ak(other)).unwrap() == Some(true) && e.drop_from(&b, &d, &ak(other)).unwrap() <= e.wall().0);
    let before = (e.part_keeps(&w).unwrap(), e.replaced_at(&w, &d, &ak(kept)).unwrap(), e.replaced_at(&w, &d, &ak(other)).unwrap());
    let live: Vec<u64> = e.header(&w).unwrap().aspects.iter().map(|a| if a.ak == ak(kept) { u64::MAX } else { 0 }).collect();
    assert_eq!(before, (live, None, None), "W's kept part current (kept while live), its other part undated");
    e.drop_body(&b, &d, &ak(other)).unwrap();
    assert_eq!((e.part_keeps(&w).unwrap(), e.replaced_at(&w, &d, &ak(kept)).unwrap(), e.replaced_at(&w, &d, &ak(other)).unwrap()), before, "a covered drop moved W");
}

/// Peer `p` listens for commit events on every thing.
fn watch(p: &mut Peer) {
    p.engine.listen_commits(std::sync::Arc::new(|_| true));
    p.drain_events();
}

/// The commits on `(d, A)` commit events named since the last drain.
fn told(p: &mut Peer, d: Tid) -> Vec<CommitId> {
    let mut out = Vec::new();
    for e in p.drain_events() {
        if let osis_engine::Event::Commits(ch) = e {
            out.extend(ch.iter().filter(|x| x.tid == d && x.ak == ak(A)).map(|x| x.id));
        }
    }
    out
}

// spec/history.md §3 The setting, notes/api.md Commits: what is listed follows the setting,
// whatever order the setting and the bodies arrive in, and across a restart: kept an hour after
// replaced, then not; the body leaving history as its window passes is told to a commit
// listener, and nothing that stays is told
#[test]
fn history_follows_the_setting_and_leaving_is_told_in_any_order() {
    let (mut lp, d) = setup();
    let base = base(&mut lp);
    let x = set(&mut lp, 0, d, &setting(&[(A, keep(HOUR))]));
    let v1 = put(&mut lp, 1, d, "one");
    let v2 = put(&mut lp, 1, d, "two");
    let pks = [pack(&mut lp, 0, &x), pack(&mut lp, 1, &v1), pack(&mut lp, 1, &v2)];
    let now = lp.peers[0].engine.wall();
    let orders = [[0, 1, 2], [1, 0, 2], [1, 2, 0], [2, 1, 0], [0, 2, 1], [2, 0, 1]].map(|o| (o, false));
    for (order, restart) in orders.into_iter().chain([([1, 2, 0], true)]) {
        let mut p = fresh(d, &base, &order.map(|i| &pks[i]), now);
        if restart {
            p.restart(355).unwrap();
        }
        assert!(listed(&mut p, &v1, d), "{order:?}: in history");
        assert!(listed(&mut p, &v2, d), "{order:?}: live");
        watch(&mut p);
        p.clock.advance(HOUR - 5_000);
        p.tick().unwrap();
        assert!(told(&mut p, d).is_empty(), "{order:?}: nothing leaves before its window passes");
        p.clock.advance(7_000);
        p.tick().unwrap();
        assert_eq!(told(&mut p, d), vec![v1], "{order:?}: told as it leaves");
        assert!(!listed(&mut p, &v1, d) && listed(&mut p, &v2, d), "{order:?}: out an hour after replaced");
        p.clock.advance(10 * HOUR);
        p.tick().unwrap();
        assert!(told(&mut p, d).is_empty(), "{order:?}: the live one stays");
    }
}

// spec/history.md §3 The setting (notes/engine-retention-history.md Rules, 1): a setting arriving late, stamped while a body was
// still in history, brings back a body that left meanwhile where it is still held: listed and told
// again; a later shortening by its stamp takes it out again, told
#[test]
fn late_setting_brings_back_and_is_told() {
    let (mut lp, d) = setup();
    set(&mut lp, 0, d, &setting(&[(A, keep(HOUR))]));
    let v1 = put(&mut lp, 1, d, "one");
    put(&mut lp, 1, d, "two");
    lp.sync_all().unwrap();
    // Carol extends while v1 is in history; Alice receives it two hours later
    let late = set(&mut lp, 2, d, &setting(&[(A, keep(10 * HOUR))]));
    let pk = pack(&mut lp, 2, &late);
    watch(&mut lp.peers[0]);
    lp.advance(2 * HOUR);
    lp.peers[0].tick().unwrap();
    assert_eq!(told(&mut lp.peers[0], d), vec![v1], "left");
    assert!(!listed(&mut lp.peers[0], &v1, d));
    lp.deliver(0, &pk).unwrap();
    assert!(listed(&mut lp.peers[0], &v1, d), "back where held");
    assert!(told(&mut lp.peers[0], d).contains(&v1), "told as it comes back");
    let short = set(&mut lp, 0, d, &setting(&[(A, keep(HOUR))]));
    assert!(lp.peers[0].engine.header(&short).is_some());
    assert!(!listed(&mut lp.peers[0], &v1, d), "out from the shortening's stamp");
    assert!(told(&mut lp.peers[0], d).contains(&v1), "told as it leaves");
}

// spec/history.md §3 The setting: the first setting keeping an aspect, arriving after bodies
// replaced since its stamp, shows the held ones and tells them
#[test]
fn first_keeping_setting_arriving_late_shows_and_tells() {
    let (mut lp, d) = setup();
    let late = set(&mut lp, 2, d, &setting(&[(A, keep(10 * HOUR))]));
    let pk = pack(&mut lp, 2, &late);
    let v1 = put(&mut lp, 1, d, "one");
    let v2 = put(&mut lp, 1, d, "two");
    for c in [v1, v2] {
        let p = pack(&mut lp, 1, &c);
        lp.deliver(0, &p).unwrap();
    }
    assert!(!listed(&mut lp.peers[0], &v1, d), "no history promised yet");
    watch(&mut lp.peers[0]);
    lp.deliver(0, &pk).unwrap();
    assert!(listed(&mut lp.peers[0], &v1, d), "in history from the setting's stamp");
    assert!(told(&mut lp.peers[0], d).contains(&v1), "told as it shows");
    lp.advance(11 * HOUR);
    lp.peers[0].tick().unwrap();
    assert!(!listed(&mut lp.peers[0], &v1, d) && told(&mut lp.peers[0], d).contains(&v1), "and as it leaves");
}

// notes/engine-retention-dating.md Leaving history, notes/api.md Commits (listeners): a snapshot whose
// carried write a later write kills leaves the listing at its keep bound, and is told then.
#[test]
fn a_snapshot_is_told_leaving_history() {
    let (mut lp, d) = setup();
    set(&mut lp, 0, d, &setting(&[(A, keep(10 * 60_000))]));
    let x1 = put(&mut lp, 0, d, "one");
    let s = lp.peers[0].engine.snapshot(&d, &ak(A)).unwrap().unwrap();
    lp.advance(1_000);
    lp.peers[0].engine.listen_commits(std::sync::Arc::new(|_: &Tid| true));
    put(&mut lp, 0, d, "two");
    assert!(listed(&mut lp.peers[0], &x1, d) && listed(&mut lp.peers[0], &s, d), "in history");
    lp.peers[0].drain_events();
    lp.advance(11 * 60_000);
    lp.peers[0].tick().unwrap();
    let mut told = Vec::new();
    for e in lp.peers[0].drain_events() {
        if let osis_engine::Event::Commits(ch) = e {
            told.extend(ch.iter().filter(|x| x.tid == d).map(|x| x.id));
        }
    }
    for c in [x1, s] {
        assert!(!listed(&mut lp.peers[0], &c, d) && told.contains(&c), "{c:?} left history, told");
    }
}

// spec/history.md §3 The setting: a body leaves history when the current setting stops keeping
// it, never before it was replaced. Alice keeps the register 10 min after replaced and writes it;
// Bob replaces it; Carol replaces it again. A node whose clock is behind all of it gets Carol's
// write before Bob's: Alice's write is dated at Bob's stamp whatever the order (its row is its
// replaced-at), in history until the clock passes 10 min after it, and told once out.
#[test]
fn a_late_row_leaves_no_earlier_than_replaced() {
    let (mut lp, d) = setup();
    let base = base(&mut lp);
    let early = lp.peers[0].engine.wall();
    let keep = set(&mut lp, 0, d, &setting(&[(A, keep(10 * 60_000))]));
    let v = put(&mut lp, 0, d, "alice");
    lp.sync_all().unwrap();
    let b = put(&mut lp, 1, d, "bob");
    lp.sync_all().unwrap();
    let c = put(&mut lp, 2, d, "carol");
    let packs: Vec<Package> = [(0, keep), (0, v), (2, c), (1, b)].iter().map(|(i, x)| pack(&mut lp, *i, x)).collect();
    let mut p = fresh(d, &base, &packs.iter().collect::<Vec<_>>(), early);
    p.engine.listen_commits(std::sync::Arc::new(|_: &Tid| true));
    p.drain_events();
    let told = |p: &mut Peer| -> Vec<CommitId> { p.drain_events().into_iter().filter_map(|e| if let osis_engine::Event::Commits(ch) = e { Some(ch.iter().filter(|x| x.tid == d).map(|x| x.id).collect::<Vec<_>>()) } else { None }).flatten().collect() };
    let now = lp.peers[0].engine.wall();
    p.clock.set(now);
    p.tick().unwrap();
    assert!(listed(&mut p, &v, d) && !told(&mut p).contains(&v), "in history, not told");
    p.clock.set(Time(now.0 + 10 * 60_000 + 1_000));
    p.tick().unwrap();
    assert!(!listed(&mut p, &v, d));
    assert!(told(&mut p).contains(&v), "told once out");
}

// spec/crdt.md §4.8, §4.7: on an aspect keeping history, a value overwritten only by an expiring
// one is live (needs a carrier) at every node, live or loaded fresh, and reads again at every node
// once that one ends, its removal in place included
#[test]
fn value_beaten_only_by_an_expiring_one_reads_again_kept() {
    let (mut lp, d) = setup();
    set(&mut lp, 2, d, &setting(&[(A, keep(10 * HOUR))]));
    let v1 = put(&mut lp, 1, d, "one");
    let mut m = Mutation::new();
    let end = lp.peers[1].engine.wall().0 + HOUR;
    m.expires(d, &ak(A), Time(end)).unwrap();
    m.set(d, &ak(A), &s("brief")).unwrap();
    lp.peers[1].commit(m).unwrap().unwrap();
    lp.sync_all().unwrap();
    lp.peers[2].restart(77).unwrap();
    for i in 0..3 {
        assert_eq!(lp.peers[i].engine.get(&d, &ak(A)).unwrap(), Some(s("brief")), "peer {i}");
        assert!(lp.peers[i].engine.delta_live(&v1, &d, &ak(A)).unwrap(), "peer {i}: live");
    }
    lp.advance(2 * HOUR);
    for i in 0..3 {
        lp.peers[i].tick().unwrap();
        assert_eq!(lp.peers[i].engine.get(&d, &ak(A)).unwrap(), Some(s("one")), "peer {i}: back once it ends");
    }
    lp.peers[0].restart(78).unwrap();
    assert_eq!(lp.peers[0].engine.get(&d, &ak(A)).unwrap(), Some(s("one")), "loaded fresh");
}

// fast by construction: judging an aspect's purge-on-replace bodies beside an expiring write
// reads each body's deaths from the held writes, never a state without the expiring writes
#[test]
fn judging_beside_an_expiring_write_reads_no_judging_state() {
    const L: &str = "t:list.0";
    let (mut lp, d) = setup();
    set(&mut lp, 2, d, &setting(&[(L, History::PurgeOnReplace)]));
    lp.sync_all().unwrap();
    let add = |lp: &mut LocalPeer, v: &str, brief: bool| {
        let mut m = Mutation::new();
        if brief {
            let end = lp.peers[1].engine.wall().0 + HOUR;
            m.expires(d, &ak(L), Time(end)).unwrap();
        }
        m.op(d, &LIST, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Insert { at: 0, items: vec![s(v)] } }).unwrap();
        lp.peers[1].commit(m).unwrap().unwrap();
    };
    add(&mut lp, "brief", true);
    for i in 0..20 {
        add(&mut lp, &format!("v{i}"), false);
    }
    osis_base::costs::take();
    add(&mut lp, "later", false);
    let reads = osis_base::costs::take().iter().find(|x| x.0 == "retention: judging states read").map_or(0, |x| x.2);
    assert_eq!(reads, 0, "no judging state for the 21 live lasting bodies");
}

// spec/crdt.md §4.8, spec/history.md §1 (Bodies and deaths), §14: on an aspect keeping history, a
// value overwritten only by an expiring one is live, not replaced: undated and listed at every
// node, live or loaded fresh; undoing the expiring write reads it; once a lasting write
// overwrites it, it is dated there
#[test]
fn a_value_overwritten_only_by_an_expiring_one_is_not_replaced() {
    let (mut lp, d) = setup();
    set(&mut lp, 2, d, &setting(&[(A, keep(10 * HOUR))]));
    let v1 = put(&mut lp, 1, d, "one");
    let mut m = Mutation::new();
    let end = lp.peers[1].engine.wall().0 + HOUR;
    m.expires(d, &ak(A), Time(end)).unwrap();
    m.set(d, &ak(A), &s("brief")).unwrap();
    let x = lp.peers[1].commit(m).unwrap().unwrap();
    lp.sync_all().unwrap();
    lp.peers[2].restart(79).unwrap();
    for i in 0..3 {
        let p = &mut lp.peers[i];
        assert_eq!(p.engine.replaced_at(&v1, &d, &ak(A)).unwrap(), None, "peer {i}: not replaced");
        assert!(listed(p, &v1, d), "peer {i}: listed");
    }
    let mut m = Mutation::new();
    m.undo(x);
    lp.peers[1].engine.write(m).unwrap();
    assert_eq!(lp.peers[1].engine.get(&d, &ak(A)).unwrap(), Some(s("one")), "undoing the expiring write reads the value");
    let v2 = put(&mut lp, 0, d, "two");
    lp.sync_all().unwrap();
    for i in 0..3 {
        let e = &mut lp.peers[i].engine;
        assert_eq!(e.replaced_at(&v1, &d, &ak(A)).unwrap(), Some(e.header(&v2).unwrap().ts), "peer {i}: dated at the lasting write");
    }
}

// spec/sync-compaction.md §1 (Own bodies), spec/crdt.md §4.8: with no history kept, an own
// value overwritten only by another's expiring one has no dead write: it is live and kept under
// others' covers; a lasting overwrite makes it droppable under them
#[test]
fn an_own_value_overwritten_only_by_an_expiring_one_is_kept_under_others_covers() {
    let (mut lp, d) = setup();
    let v1 = put(&mut lp, 0, d, "one");
    let mut m = Mutation::new();
    let end = lp.peers[1].engine.wall().0 + HOUR;
    m.expires(d, &ak(A), Time(end)).unwrap();
    m.set(d, &ak(A), &s("brief")).unwrap();
    let x = lp.peers[1].commit(m).unwrap().unwrap();
    lp.sync_all().unwrap();
    let e = &mut lp.peers[0].engine;
    assert_eq!(e.get(&d, &ak(A)).unwrap(), Some(s("brief")));
    assert!(e.delta_live(&v1, &d, &ak(A)).unwrap(), "only an expiring write supersedes it");
    assert!(e.own_kept_under(&x, &v1, &d, &ak(A)).unwrap(), "kept under another's cover");
    let v2 = put(&mut lp, 1, d, "two");
    lp.sync_all().unwrap();
    let e = &mut lp.peers[0].engine;
    assert!(!e.delta_live(&v1, &d, &ak(A)).unwrap());
    assert!(!e.own_kept_under(&v2, &v1, &d, &ak(A)).unwrap(), "a lasting overwrite: droppable under another's cover");
}

// spec/sync-compaction.md §1 (Own bodies), spec/crdt.md §4.8: an own root reset is a write (§5.1)
// like any other: only another's expiring write over it, it is not dead and stays under others'
// covers; a lasting one implies a later reset, so it is dead and drops under them
#[test]
fn an_own_root_reset_is_kept_under_others_covers_while_only_an_expiring_write_follows() {
    let (mut lp, d) = setup();
    put(&mut lp, 1, d, "one");
    let mut m = Mutation::new();
    m.remove_aspect(d, &ak(A)).unwrap();
    let r = lp.peers[0].commit(m).unwrap().unwrap();
    lp.advance(1_000);
    let mut m = Mutation::new();
    let end = lp.peers[1].engine.wall().0 + HOUR;
    m.expires(d, &ak(A), Time(end)).unwrap();
    m.set(d, &ak(A), &s("brief")).unwrap();
    let x = lp.peers[1].commit(m).unwrap().unwrap();
    lp.sync_all().unwrap();
    let e = &mut lp.peers[0].engine;
    assert!(e.own_kept_under(&x, &r, &d, &ak(A)).unwrap(), "only an expiring write follows it");
    let v2 = put(&mut lp, 1, d, "two");
    lp.sync_all().unwrap();
    assert!(!lp.peers[0].engine.own_kept_under(&v2, &r, &d, &ak(A)).unwrap(), "a lasting write implies a later reset");
}

/// A random history of settings by two admins, Bob's writes on `A` and Alice's snapshots over
/// either aspect; a fresh node takes it in a random order, dropping what it may as covered along
/// the way, then is served everything again (a holder answering what it counts missing) and drops
/// what it may. It must list on `A` what a node given everything in order, served alike, lists. Commits listed by the reference.
fn heard_in_any_order(seed: u64) -> usize {
    let mut r = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut below = |n: u64| {
        r ^= r << 13;
        r ^= r >> 7;
        r ^= r << 17;
        r % n
    };
    let (mut lp, d) = setup();
    let base = base(&mut lp);
    let known: BTreeSet<CommitId> = lp.peers[0].engine.commit_ids().into_iter().collect();
    let entries = [None, Some(keep(10 * 60_000)), Some(keep(40 * 60_000)), Some(History::FOREVER), Some(History::PurgeOnReplace)];
    for i in 0..14 {
        match below(8) {
            0 | 1 => {
                let x = match entries[below(entries.len() as u64) as usize] {
                    Some(h) => setting(&[(A, h)]),
                    None => setting(&[]),
                };
                set_setting(&mut lp, [0, 2][below(2) as usize], d, &x);
            }
            2..=5 => {
                let mut m = Mutation::new();
                m.set(d, &ak(A), &s(&format!("v{i}"))).unwrap();
                lp.peers[1].commit(m).unwrap().unwrap();
            }
            _ => {
                lp.sync_all().unwrap();
                let on = ["retention^.0", A][below(2) as usize];
                lp.peers[0].engine.snapshot(&d, &ak(on)).unwrap();
            }
        }
        lp.advance(below(15 * 60_000));
    }
    lp.sync_all().unwrap();
    lp.advance(below(30 * 60_000));
    let at = lp.peers[0].engine.wall();
    let mut new: Vec<(osis_base::Ts, CommitId)> = lp.peers[0].engine.commit_ids().into_iter().filter(|c| !known.contains(c)).map(|c| (lp.peers[0].engine.header(&c).unwrap().ts, c)).collect();
    new.sort();
    let packs: Vec<(CommitId, Package)> = new.iter().filter_map(|(_, c)| Some((*c, lp.peers[0].engine.package(c).unwrap()?))).collect();
    let on_a = |p: &mut Peer| -> BTreeSet<CommitId> { packs.iter().map(|x| x.0).filter(|c| listed(p, c, d)).collect() };
    let in_order: Vec<&Package> = packs.iter().map(|x| &x.1).collect();
    // every covered body a node may drop, dropped: a live body none of whose writes the setting
    // keeps goes under a cover and is listed no more, at every node that drops it alike
    let settle = |p: &mut Peer| {
        for (c, _) in &packs {
            for (t, k) in p.engine.covered_drops(c).unwrap() {
                let _ = p.engine.drop_body(c, &t, &k);
            }
        }
    };
    // a holder answering what the node counts missing, then every drop it may make
    let serve = |p: &mut Peer| {
        for x in &in_order {
            p.engine.ingest(&x.bytes, x.blobs.clone()).unwrap();
        }
        settle(p);
    };
    let mut reference = fresh(d, &base, &in_order, at);
    serve(&mut reference);
    let want = on_a(&mut reference);
    let mut order: Vec<&Package> = in_order.clone();
    for i in (1..order.len()).rev() {
        order.swap(i, below(i as u64 + 1) as usize);
    }
    let mut p = fresh(d, &base, &[], at);
    for x in &order {
        p.engine.ingest(&x.bytes, x.blobs.clone()).unwrap();
        if below(3) == 0 {
            settle(&mut p);
        }
    }
    serve(&mut p);
    let got = on_a(&mut p);
    assert_eq!(got, want, "seed {seed}: listed on {A} unlike a node given everything in order");
    want.len()
}

// spec/history.md §4 Fetched back: a snapshot dropped as covered while no held setting kept
// history for its aspect, then a setting stamped before it was replaced heard, keeping it: it is
// back in history, fetched and listed as at a node that heard the setting first (its drop's date
// is bounded by when it dropped, `Dating::Undated`; a snapshot has no keep while live).
#[test]
fn a_drop_made_before_any_setting_is_fetched_back_by_one_stamped_earlier() {
    let (mut lp, d) = setup();
    let base = base(&mut lp);
    let x = set(&mut lp, 0, d, &setting(&[(A, History::FOREVER)]));
    let b1 = put(&mut lp, 1, d, "v1");
    lp.sync_all().unwrap();
    let s1 = lp.peers[0].engine.snapshot(&d, &ak(A)).unwrap().unwrap();
    let b2 = put(&mut lp, 1, d, "v2");
    lp.sync_all().unwrap();
    let s2 = lp.peers[0].engine.snapshot(&d, &ak(A)).unwrap().unwrap();
    let at = lp.peers[0].engine.wall();
    let [px, p1, ps1, p2, ps2] = [x, b1, s1, b2, s2].map(|c| pack(&mut lp, 0, &c));
    let mut p = fresh(d, &base, &[&p1, &ps1, &p2, &ps2], at);
    assert!(p.engine.covered_drops(&s1).unwrap().contains(&(d, ak(A))), "no setting held: covered, nothing keeps it");
    p.engine.drop_body(&s1, &d, &ak(A)).unwrap();
    assert!(!listed(&mut p, &s1, d));
    p.engine.ingest(&px.bytes, px.blobs.clone()).unwrap();
    p.engine.ingest(&ps1.bytes, ps1.blobs.clone()).unwrap();
    assert!(listed(&mut p, &s1, d), "the setting heard puts it back in history, fetched again");
}

// spec/history.md §1 Replaced at: of two snapshots at one stamp carrying the same writes, the
// lower ID covers the other (spec/sync-compaction.md §1) and so keeps their history: the other
// is not dated by their deaths and drops under it, as it does at a node that dropped it before
// they died.
#[test]
fn of_two_snapshots_at_one_stamp_the_lower_keeps_the_history() {
    let (mut lp, d) = setup();
    let base = base(&mut lp);
    let x = set(&mut lp, 0, d, &setting(&[(A, History::FOREVER)]));
    let b1 = put(&mut lp, 1, d, "v1");
    lp.sync_all().unwrap();
    lp.advance(1_000);
    let s0 = lp.peers[0].engine.snapshot(&d, &ak(A)).unwrap().unwrap();
    let s2 = lp.peers[2].engine.snapshot(&d, &ak(A)).unwrap().unwrap();
    let ts = |lp: &mut LocalPeer, c: &CommitId| lp.peers[0].engine.header(c).unwrap_or_else(|| lp.peers[2].engine.header(c).unwrap()).ts;
    assert_eq!(ts(&mut lp, &s0), ts(&mut lp, &s2), "one stamp");
    let b2 = put(&mut lp, 1, d, "v2");
    lp.sync_all().unwrap();
    let at = lp.peers[0].engine.wall();
    let packs: Vec<Package> = [x, b1, s0, s2, b2].iter().map(|c| pack(&mut lp, 0, c)).collect();
    let mut p = fresh(d, &base, &packs.iter().collect::<Vec<_>>(), at);
    let (lo, hi) = (s0.min(s2), s0.max(s2));
    assert!(p.engine.covered_drops(&hi).unwrap().contains(&(d, ak(A))), "the lower keeps its history: it drops");
    assert!(p.engine.covered_drops(&lo).unwrap().is_empty(), "the lower is kept, replaced");
    assert!(listed(&mut p, &lo, d));
}

// spec/history.md §3 Timeline: a setting dropped as covered stays in its thing's timeline by
// the entries its drop keeps (`Dropped::setting`), also as the store is loaded afresh, so a
// setting heard later finds the interval it ends as at a node that held the dropped one.
#[test]
fn a_setting_dropped_as_covered_stays_in_the_timeline() {
    let (mut lp, d) = setup();
    let s1 = set(&mut lp, 0, d, &setting(&[(A, keep(10 * 60_000))]));
    set(&mut lp, 0, d, &setting(&[]));
    let r = ak("retention^.0");
    lp.peers[0].engine.snapshot(&d, &r).unwrap().unwrap();
    lp.advance(30 * 60_000);
    let e = &mut lp.peers[0].engine;
    e.drop_body(&s1, &d, &r).unwrap();
    assert!(e.core.ix.retention.get(&d).is_some_and(|l| l.keys().any(|p| p.commit == s1)), "its entries stay in the timeline");
    e.check_index();
}

// spec/history.md §3 In history, §4 Fetched back, Determined (notes/convergence-design.md piece
// 2): settings, covers and bodies reaching a node in any order, covered drops made between, show
// the history a node given everything in order shows, once holders answer what it counts missing.
/// Seeds: OSIS_HEARD_START, OSIS_HEARD_SEEDS (default 0..300, a tenth at small size).
#[test]
#[ignore = "property"]
fn heard_in_any_order_large() {
    let range = osis_base::testenv::Seeds::from_env("OSIS_HEARD_START", "OSIS_HEARD_SEEDS", osis_base::testenv::large(0..300));
    let listed = range.run("setting::heard_in_any_order_large", heard_replay, heard_in_any_order);
    osis_base::testenv::reach_floor("seeds listing history", listed.into_iter().map(|n| usize::from(n > 0)), 1, 2);
}

fn heard_replay(s: u64) -> String {
    format!("OSIS_HEARD_START={s} OSIS_HEARD_SEEDS=1 cargo test -p osis-engine --test it -- --ignored --exact setting::heard_in_any_order_large")
}

// spec/history.md §3 Settings kept (settings go oldest first): the newest setting, live and
// covered by a snapshot of the setting, stays held while an older setting is: node-sync's covered
// drop and the drop verdict read one keep bound (`bounds::kept_until`), so neither drops it
// (notes/verdicts-design.md Faces, two derivations of what keeps a body).
#[test]
fn the_newest_setting_stays_while_an_older_is_held() {
    let (mut lp, d) = setup();
    set(&mut lp, 0, d, &setting(&[(A, keep(10 * 60_000))]));
    let s2 = set(&mut lp, 0, d, &setting(&[(A, History::FOREVER)]));
    let r = ak("retention^.0");
    lp.advance(1_000);
    let e = &mut lp.peers[0].engine;
    let snap = e.snapshot(&d, &r).unwrap().unwrap();
    assert_eq!(e.covered(&snap, &s2, &d, &r).unwrap(), Some(true));
    let refused = e.drop_body(&s2, &d, &r).unwrap_err();
    assert!(refused.to_string().contains("kept"), "{refused}");
    assert!(e.body_not_dropped(&s2, &d, &r));
    assert_eq!(crate::covered::drop_all_covered(e).unwrap(), Vec::<osis_base::CommitId>::new(), "node-sync's covered drops keep it too");
}
