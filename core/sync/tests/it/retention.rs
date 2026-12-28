//! Retention across nodes (spec/history.md §4 Keep bound): a body in history leaves no node by
//! compaction, and nodes that may purge it delete it at a node keeping S in a blind store only `MAX_DRIFT` after it
//! left history. Node 0 (admin) keeps thing 0's value an hour after replaced; node 1's account
//! syncs it (kept in a blind store), node 2's reads.

use crate::harness::Step::*;
use crate::harness::history::{Gives, value_ak, world_of};
use crate::harness::{World, fixture_with, play};
use osis_base::format::MAX_DRIFT_MS;
use osis_base::{BlobId, CommitId, Tid, Value};
use osis_engine::Mutation;
use osis_schema::core_types as ct;

const HOUR_MS: u64 = 3_600_000;

/// Thing 0 with its value kept an hour after replaced, written ("one", returned), replaced and
/// covered by node 0's snapshot, synced. Built once per process (`fixture_with`).
/// S the thing's kept unit (node 1 keeps it in a blind store).
fn covered_in_history() -> (World, Tid, osis_engine::sync::Unit, CommitId) {
    let (w, (t, s, one)) = fixture_with("retention covered in history", || {
        let mut w = world_of(0, 3, 3);
        // `run` looks a minute ahead, never to the keep bound: only `advance` passes it
        w.horizon_ms = 60_000;
        play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Syncs), Grant(0, 0, 2, Gives::Reads), Run]);
        let t = w.history.things[0].0;
        let s = osis_engine::sync::Unit::kept(t);
        let keep: ct::RetentionSetting = [(value_ak(), ct::RetentionEntry { history: Some(osis_schema::History::AfterReplaced(HOUR_MS)), ..Default::default() })].into_iter().collect();
        let set = |w: &mut World, v: &str| w.set_value(0, t, v).unwrap();
        w.write(0, |e| {
            let mut m = Mutation::new();
            m.set(t, &ct::RETENTION, &keep).unwrap();
            e.commit(m).unwrap();
        });
        w.run();
        let one = set(&mut w, "one");
        w.run();
        w.advance(10);
        set(&mut w, "two");
        w.write(0, |e| e.snapshot(&t, &value_ak())).unwrap().expect("a snapshot");
        w.run();
        (w, (t, s, one))
    });
    (w, t, s, one)
}

fn entries_of(w: &mut World, i: usize, s: &osis_engine::sync::Unit, c: &CommitId) -> Vec<BlobId> {
    let es = w.store(i).entries(s).unwrap();
    es.into_iter().filter(|e| w.engine(0).blob_commit(&e.blob) == Some(*c)).map(|e| e.blob).collect()
}

// promise: body-leaves-for-a-reason
// spec/history.md §4 (keep bounds): before a body leaves history it leaves a node only by purge
// request, expiry or as invalid: compaction does not drop it. A replaced value kept an hour, under
// a snapshot covering it, is still held at the writer, a reader and the node keeping S in a blind store
// half an hour on.
#[test]
fn a_covered_body_in_history_stays_everywhere() {
    let (mut w, t, s, one) = covered_in_history();
    w.advance(HOUR_MS / 2);
    w.run();
    for i in [0, 2] {
        assert!(w.engine(i).body_not_dropped(&one, &t, &value_ak()), "node {i} dropped a body in history");
    }
    assert!(!entries_of(&mut w, 1, &s, &one).is_empty(), "node 1 lost a body in history");
}

// spec/history.md §4 (unread delete margin): nodes that may purge a body do not delete it at a peer keeping
// it unread before `MAX_DRIFT` past its leaving history, on their clock. Past the hour (out of
// history) and within the margin, node 1 still holds it, while the writer and the reader, whose
// own entries follow the keep bound alone, dropped theirs.
#[test]
fn a_body_out_of_history_stays_at_a_node_keeping_it_in_a_blind_store_for_the_margin() {
    let (mut w, _, s, one) = covered_in_history();
    w.advance(HOUR_MS + MAX_DRIFT_MS / 2);
    w.run();
    for i in [0, 2] {
        assert!(entries_of(&mut w, i, &s, &one).is_empty(), "node {i}: its entry outlived the keep bound");
    }
    assert!(!entries_of(&mut w, 1, &s, &one).is_empty(), "deleted at node 1 within MAX_DRIFT of leaving history");
}

// promise: body-leaves-for-a-reason
// spec/history.md §4 (Keep bounds; Covered), spec/sync-judgement.md §4 (covered and dropped), spec/sync.md §2:
// a covered body leaves the stores once out of history and past the margin, by time alone: no
// later write moves it.
#[test]
fn a_covered_body_leaves_by_time_alone() {
    let (mut w, _, s, one) = covered_in_history();
    w.advance(HOUR_MS + MAX_DRIFT_MS + 60_000);
    w.run();
    for i in 0..3 {
        assert!(entries_of(&mut w, i, &s, &one).is_empty(), "node {i} still holds the covered body's entry");
    }
}

// spec/history.md §12 (Judged at the end of the pass; The passes): a peer that never stops
// sending holds no judgement back. Node 0 writes thing 0's value, too large to come inline,
// twice per two world steps, so node 1 is never without a body of it to fetch; meanwhile node 1
// takes T, a thing nothing there needs, by hand. T goes while node 0 still sends: each read of
// the connection is a delivery of its own, ending once what it brought is applied and what its
// step asked answered. Failed with one delivery per connection, under way while anything was
// in hand there: T stayed until node 0 stopped.
#[test]
fn a_peer_that_never_stops_sending_holds_no_judgement_back() {
    let mut w = world_of(0, 2, 2);
    play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Reads), Run]);
    let thing = w.history.things[0].0;
    let mut n = 0u64;
    let mut chat = |w: &mut World| {
        for _ in 0..2 {
            n += 1;
            // incompressible: it never comes inline
            let mut x = n;
            let v: String = (0..20_000).map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                char::from(b'a' + (x % 26) as u8)
            }).collect();
            w.set_value(0, thing, &v).unwrap();
        }
        w.step_or_wake();
        w.step_or_wake();
    };
    // node 1 holds the keys of its author, or it would wait for them
    let me = w.node(0).account.unwrap().actor;
    let (t, pk) = w.write(0, |e| {
        let mut m = Mutation::new();
        let t = e.new_thing(&mut m, me);
        let c = e.commit(m).unwrap().unwrap();
        (t, e.package(&c).unwrap().unwrap())
    });
    for _ in 0..30 {
        chat(&mut w);
    }
    let mono = w.engine(1).mono();
    assert!(!w.node(1).node.streams().clone().deliveries(mono).is_empty(), "control: node 1 takes a delivery");
    w.write(1, |e| {
        let p = e.open_pass();
        e.ingest(&pk.bytes, pk.blobs).unwrap();
        e.close_pass(p).unwrap();
    });
    assert!(w.engine(1).core.created(&t).is_some(), "control: T arrived inside a delivery");
    let mut gone = false;
    for _ in 0..120 {
        if gone {
            break;
        }
        chat(&mut w);
        gone |= w.engine(1).core.created(&t).is_none();
    }
    assert!(w.step_or_wake(), "control: node 0 still sends");
    assert!(gone, "T, which nothing at node 1 needs, goes while node 0 still sends");
}

// spec/sync-judgement.md §1 Bodies, spec/history.md §9 Expiry: a commit's deltas ending apart are a
// blob each, so a node keeping the thing in a blind store deletes each at its own time, alone; a
// reader that was away takes what is left, reads what the ended one had replaced, and misses nothing.
#[test]
fn a_blind_store_deletes_each_delta_at_its_own_time() {
    let mut w = world_of(0, 3, 3);
    w.horizon_ms = 60_000;
    play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Syncs), Grant(0, 0, 2, Gives::Reads), Run]);
    let t = w.history.things[0].0;
    let s = osis_engine::sync::Unit::kept(t);
    let lasting = osis_base::Ak::new("u:lasting.0").unwrap();
    let text = |v: &str| osis_base::Value::Str(v.into());
    let before = w.engine(2).get(&t, &value_ak()).unwrap();
    assert!(before.is_some(), "control: the brief write replaces a value");
    w.power_off(2);
    let c = w.write(0, |e| {
        let mut m = Mutation::new();
        let ends = osis_base::Time(e.wall().0 + HOUR_MS);
        m.set(t, &value_ak(), &text("brief")).unwrap().expires(t, &value_ak(), ends).unwrap();
        m.set(t, &lasting, &text("stays")).unwrap();
        e.commit(m).unwrap().unwrap()
    });
    w.run();
    let held = entries_of(&mut w, 1, &s, &c);
    let ends = |w: &World| held.iter().filter_map(|b| w.store(1).entry(&s, b).unwrap()).map(|e| e.expires.is_some()).collect::<std::collections::BTreeSet<_>>();
    assert_eq!((held.len(), ends(&w)), (2, [false, true].into()), "a blob per time its deltas end");
    w.power_off(0);
    w.advance(HOUR_MS + 1_000);
    w.run();
    assert_eq!(ends(&w), [false].into(), "the ended one went, with nobody else on");
    w.power_on(2);
    w.run();
    let e = w.engine(2);
    assert_eq!((e.get(&t, &lasting).unwrap(), e.get(&t, &value_ak()).unwrap()), (Some(text("stays")), before));
    assert!(e.commit_parts_missing().get(&c).is_none_or(|x| x.is_empty()), "nothing of it is missing");
}

// promise: deleted-stays-deleted, blind-store-learns
// spec/history.md §8 Purge, spec/sync-store.md Properties (What a store learns): a value kept for good, a map
// key and the aspect they are of are nowhere in what node 1, keeping the thing in a blind store, was ever
// given. Purged while node 2 is away, they reach it as purged however late it comes back and with node 1 alone
// on: nothing on its disk gives them any more. The commit's header stays, so it lists it as purged (Lasting).
#[test]
fn a_purge_reaches_one_away_for_long() {
    let mut w = World::new(0);
    w.record = true;
    (0..3).for_each(|_| _ = w.add_node());
    crate::harness::history::introduce(&mut w);
    play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Syncs), Grant(0, 0, 2, Gives::Reads), Run]);
    let t = w.history.things[0].0;
    let ak = osis_base::Ak::new("u:named_mark_51c.0").unwrap();
    let forever = ct::RetentionEntry { history: Some(osis_schema::History::Forever), ..Default::default() };
    let made = |w: &mut World, f: &dyn Fn(&mut Mutation)| w.write(0, |e| {
        let mut m = Mutation::new();
        f(&mut m);
        e.commit(m).unwrap().unwrap()
    });
    made(&mut w, &|m| _ = m.set(t, &ct::RETENTION, &ct::RetentionSetting { default: Some(forever), ..Default::default() }).unwrap());
    let c = made(&mut w, &|m| _ = m.set(t, &ak, &Value::Map([(Value::Str("KEYED-MARK-9e4".into()), Value::Str("VALUE-MARK-3b7".into()))].into())).unwrap());
    w.run();
    let found = |w: &mut World, i: usize| {
        let attack = w.forensic(i);
        ["named_mark_51c", "KEYED-MARK-9e4", "VALUE-MARK-3b7"].map(|x| attack.iter().any(|r| r.plain.windows(x.len()).any(|y| y == x.as_bytes())))
    };
    assert_eq!([0, 1, 2].map(|i| found(&mut w, i)), [[true; 3], [false; 3], [true; 3]], "the writer and the reader have them, the blind store none");
    w.power_off(2);
    made(&mut w, &|m| _ = m.purge_commit(c, t, ak.clone()));
    w.run();
    // no snapshot stands for the request, were a writer to try one
    _ = w.write(0, |e| e.snapshot(&t, &ct::PURGE.name()));
    w.run();
    w.jump(100 * 24 * HOUR_MS);
    w.rejoin(0, 1);
    w.run();
    w.power_off(0);
    w.power_on(2);
    w.rejoin(1, 2);
    w.run();
    assert_eq!(w.engine(2).get(&t, &ak).unwrap(), None);
    assert_eq!([1, 2].map(|i| found(&mut w, i)[1..].to_vec()), [[false; 2]; 2], "node 1 and node 2, after");
    assert!(w.engine(2).holds_commit(&c), "its header stays");
}

// spec/history.md §8 Purge, spec/keys.md §10 Passing on: node 1, a writer, purges a value and writes another aspect in one
// commit before it hears that node 2 was granted read without history. Node 2, which was given the purged value in a
// snapshot, is given the request though its key came after, and nothing the commit wrote beside it, replaced since.
#[test]
fn a_purge_reaches_one_granted_without_history() {
    let mut w = World::new(0);
    w.record = true;
    (0..3).for_each(|_| _ = w.add_node());
    crate::harness::history::introduce(&mut w);
    play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Writes), Run]);
    let t = w.history.things[0].0;
    let other = osis_base::Ak::new("u:other.0").unwrap();
    let c = w.write(0, |e| {
        let mut m = Mutation::new();
        m.set(t, &value_ak(), &Value::Str("PURGED-MARK-7c1".into())).unwrap().purge_by(t, &value_ak(), osis_schema::PurgeBy::Writer).unwrap();
        e.commit(m).unwrap().unwrap()
    });
    w.run();
    w.partition(0, 1);
    w.partition(1, 2);
    let to = w.node(2).account.unwrap().actor;
    w.grants_with(0, t, to, &crate::harness::grant(osis_base::Role::Read), osis_engine::flows::grants::History::None).unwrap();
    w.tell(0, t, to);
    w.run();
    let found = |w: &mut World, i: usize| {
        let attack = w.forensic(i);
        ["PURGED-MARK-7c1", "BESIDE-MARK-4e8"].map(|x| attack.iter().any(|r| r.plain.windows(x.len()).any(|y| y == x.as_bytes())))
    };
    assert_eq!(found(&mut w, 2), [true, false], "control: it is given the state");
    let r = w.write(1, |e| {
        let mut m = Mutation::new();
        m.purge_commit(c, t, value_ak());
        m.set(t, &other, &Value::Str("BESIDE-MARK-4e8".into())).unwrap();
        let r = e.commit(m).unwrap().unwrap();
        let mut m = Mutation::new();
        m.set(t, &other, &Value::Str("since".into())).unwrap();
        e.commit(m).unwrap();
        r
    });
    w.run();
    assert!(found(&mut w, 1)[1], "control: the writer has it");
    w.heal();
    [(0, 1), (1, 2), (0, 2)].into_iter().for_each(|(i, j)| w.rejoin(i, j));
    w.run();
    assert_eq!(found(&mut w, 2), [false; 2]);
    let e = w.engine(2);
    let h = e.header(&r).expect("the request");
    let held: Vec<&str> = h.aspects.iter().enumerate().filter(|(ai, _)| e.part_held(&r, *ai)).map(|(_, a)| a.ak.as_str()).collect();
    assert_eq!((held, e.get(&t, &other).unwrap()), (vec!["purge.0"], Some(Value::Str("since".into()))));
}

/// Node 0 mints a thing and writes "secret" there, which any writer may purge, and grants node 2 write without history, node 1 read. The thing and the write.
fn written_then_granted_without_history() -> (World, Tid, CommitId) {
    let mut w = world_of(0, 3, 3);
    let of = [0, 1, 2].map(|i| w.node(i).account.unwrap().actor);
    let home = w.node(0).account.unwrap();
    let t = w.write(0, |e| {
        let mut m = Mutation::new();
        let t = crate::harness::mint(e, &mut m, &home);
        e.commit(m).unwrap();
        t
    });
    let c = w.write(0, |e| {
        let mut m = Mutation::new();
        m.set(t, &value_ak(), &Value::Str("secret".into())).unwrap().purge_by(t, &value_ak(), osis_schema::PurgeBy::Writer).unwrap();
        e.commit(m).unwrap().unwrap()
    });
    w.told(0, t, of[1], &crate::harness::grant(osis_base::Role::Read)).unwrap();
    w.grants_with(0, t, of[2], &crate::harness::grant(osis_base::Role::Write), osis_engine::flows::grants::History::None).unwrap();
    w.tell(0, t, of[2]);
    w.run();
    [1, 2].into_iter().for_each(|i| crate::harness::hold(&mut w, i, t));
    w.run();
    assert_eq!([1, 2].map(|i| w.engine(i).get(&t, &value_ak()).unwrap()), [(); 2].map(|_| Some(Value::Str("secret".into()))), "control: they read it");
    (w, t, c)
}

// spec/history.md §8 Without the header, spec/keys.md §11: a writer granted without history purges what it was given in a
// snapshot, everywhere: naming the whole aspect, as it never held the header that tells which one write that is.
#[test]
fn one_granted_without_history_purges_what_it_was_given() {
    let (mut w, t, c) = written_then_granted_without_history();
    w.write(2, |e| {
        let mut m = Mutation::new();
        m.purge_commit(c, t, value_ak());
        let r = e.commit(m);
        assert!(matches!(r, Err(osis_engine::Error::UnknownCommit(x)) if x == c), "{r:?}");
        let mut m = Mutation::new();
        m.purge(osis_commit::PurgeItem::Aspect { tid: t, ak: value_ak() });
        e.commit(m).unwrap().unwrap()
    });
    w.run();
    assert_eq!([0, 1, 2].map(|i| w.engine(i).get(&t, &value_ak()).unwrap()), [None, None, None]);
}

/// Node `i` writes `v` on `t`.
fn sets(w: &mut World, i: usize, t: Tid, v: &str) -> osis_engine::Result<Option<CommitId>> {
    let v = Value::Str(v.into());
    w.write(i, |e| {
        let mut m = Mutation::new();
        m.set(t, &value_ak(), &v).unwrap();
        e.commit(m)
    })
}

/// What each of the three nodes reads on `t`.
fn read(w: &mut World, t: Tid) -> [Option<Value>; 3] {
    [0, 1, 2].map(|i| w.engine(i).get(&t, &value_ak()).unwrap())
}

// spec/permissions.md §2.1: whoever is granted write may write, purge what it was given and mint under the thing,
// though it was given nothing from before: not the commit that made the thing, minted beside the strong to it.
#[test]
fn one_granted_write_without_history_writes_purges_and_mints() {
    let (mut w, t, c) = written_then_granted_without_history();
    assert!(!w.engine(2).holds_commit(&c), "control: it was given no write from before");
    w.write(2, |e| {
        let mut m = Mutation::new();
        m.purge(osis_commit::PurgeItem::Aspect { tid: t, ak: value_ak() });
        e.commit(m).unwrap().unwrap()
    });
    w.run();
    assert_eq!(read(&mut w, t), [None, None, None]);
    sets(&mut w, 2, t, "its own").unwrap();
    w.run();
    assert_eq!(read(&mut w, t), [(); 3].map(|_| Some(Value::Str("its own".into()))));
    // a mint admin is an actor
    let f = w.write(0, |e| e.make_actor(&t)).unwrap().0;
    w.run();
    eprintln!("PROBE f {f:?} t {t:?} acts {:?} actors {:?} writes_as {:?}", w.engine(2).names().iter().map(|x| x.0).collect::<Vec<_>>(), w.engine(2).actors(&t), w.engine(2).writes_as(&t));
    let under = w.write(2, |e| {
        // a commit is by one actor: the strong as itself, the thing as its admin
        let mut m = Mutation::new();
        let record = e.thing_record(f, None);
        m.op(t, &ct::HOLDS, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Add(Value::Strong(record.tid())) }).unwrap();
        e.commit(m).unwrap();
        let mut m = Mutation::new();
        let x = m.create(record);
        m.set(x, &value_ak(), &Value::Str("under it".into())).unwrap();
        e.commit(m).unwrap();
        x
    });
    w.run();
    assert_eq!(read(&mut w, under), [(); 3].map(|_| Some(Value::Str("under it".into()))));
}

// spec/history.md §11: nobody writes on a destroyed thing, not one that never held the commit that made it, and what
// one wrote before it heard counts nowhere, whichever of the two reaches a node first.
#[test]
fn a_destroyed_thing_takes_no_write_from_one_granted_without_history() {
    for write_first in [false, true] {
        let (mut w, t, _) = written_then_granted_without_history();
        w.partition(0, 1);
        w.partition(0, 2);
        w.partition(1, 2);
        w.write(0, |e| e.destroy(&t).unwrap());
        w.advance(10);
        sets(&mut w, 2, t, "unheard").unwrap();
        // node 1 hears of one, then of the other
        let order = if write_first { [2, 0] } else { [0, 2] };
        for i in order {
            w.rejoin(i, 1);
            w.run();
            w.partition(i, 1);
        }
        w.heal();
        [(0, 1), (1, 2), (0, 2)].into_iter().for_each(|(i, j)| w.rejoin(i, j));
        w.run();
        for i in 0..3 {
            assert!(w.engine(i).destroyed(&t) && !w.engine(i).has_content(&t).unwrap(), "node {i}, write first: {write_first}");
            let r = sets(&mut w, i, t, "late");
            assert!(matches!(r, Err(osis_engine::Error::UnknownThing(_))), "node {i}, write first: {write_first}: {r:?}");
        }
        assert_eq!(read(&mut w, t), [None, None, None]);
    }
}

// spec/history.md §11: a thing ends at its record's `expires` for one that holds its record and not the commit that made
// it, with what was written there to stay longer.
#[test]
fn a_thing_ends_at_its_time_for_one_granted_without_history() {
    let mut w = world_of(0, 3, 3);
    let of = [0, 2].map(|i| w.node(i).account.unwrap().actor);
    let home = w.node(0).account.unwrap().home;
    let t = w.write(0, |e| {
        let at = osis_base::Time(e.wall().0 + 2 * osis_base::format::ROLE_KEEP_MS);
        let mut m = Mutation::new();
        let t = m.create(e.thing_record(of[0], Some(at)));
        crate::harness::history::strong_in(&mut m, home, t, true).unwrap();
        m.expires_all(at);
        e.commit(m).unwrap();
        t
    });
    w.grants_with(0, t, of[1], &crate::harness::grant(osis_base::Role::Write), osis_engine::flows::grants::History::None).unwrap();
    w.tell(0, t, of[1]);
    w.run();
    crate::harness::hold(&mut w, 2, t);
    w.run();
    sets(&mut w, 2, t, "to stay").unwrap();
    w.run();
    assert_eq!([0, 2].map(|i| w.engine(i).get(&t, &value_ak()).unwrap()), [(); 2].map(|_| Some(Value::Str("to stay".into()))));
    w.jump(3 * osis_base::format::ROLE_KEEP_MS);
    w.run();
    for i in [0, 2] {
        assert!(!w.engine(i).knows(&t) && !w.engine(i).has_content(&t).unwrap(), "node {i}");
        let r = sets(&mut w, i, t, "late");
        assert!(matches!(r, Err(osis_engine::Error::UnknownThing(_))), "node {i}: {r:?}");
    }
}

// spec/history.md §8 Lasting, §13 Listing: the header of a purged write kept for good stays under the thing's units, so a
// node granted read after the purge, with a blind store alone on, lists the write as purged, as the others do.
#[test]
fn a_purged_write_kept_for_good_is_listed_by_a_node_that_came_after() {
    let mut w = world_of(0, 3, 3);
    play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Syncs), Run]);
    let t = w.history.things[0].0;
    let forever = ct::RetentionEntry { history: Some(osis_schema::History::Forever), ..Default::default() };
    w.write(0, |e| {
        let mut m = Mutation::new();
        m.set(t, &ct::RETENTION, &ct::RetentionSetting { default: Some(forever), ..Default::default() }).unwrap();
        e.commit(m).unwrap()
    });
    let c = w.set_value(0, t, "secret").unwrap();
    w.run();
    w.write(0, |e| {
        let mut m = Mutation::new();
        m.purge_commit(c, t, value_ak());
        e.commit(m).unwrap()
    });
    w.run();
    play(&mut w, &[Grant(0, 0, 2, Gives::Reads)]);
    w.partition(0, 2);
    w.run();
    let listed = |w: &mut World, i: usize| w.engine(i).holds_commit(&c);
    assert_eq!([0, 2].map(|i| listed(&mut w, i)), [true; 2]);
    assert_ne!(w.engine(2).get(&t, &value_ak()).unwrap(), Some(Value::Str("secret".into())));
}
