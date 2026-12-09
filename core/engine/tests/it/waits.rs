#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! Re-examination of pending commits (`apply/waits.rs`): what `reexamine` leaves out must wait
//! for the same reason as a full examination would say (spec/commits.md §4).

use crate::common;
use common::*;
use osis_commit::CommitBlob;
use osis_base::{CommitId, Tid, Value, Time};
use osis_engine::local_peer::LocalPeer;
use osis_engine::{Ingested, Mutation, Reason};
use osis_schema::{PurgeBy};

fn only(bytes: &[u8], h: &osis_commit::Header, keep: impl Fn(Tid, &str) -> bool) -> Vec<u8> {
    let mut b = CommitBlob::decode(bytes).unwrap();
    b.parts.retain(|p| keep(h.aspects[p.ai].tid, h.aspects[p.ai].ak.as_str()));
    b.encode()
}

/// A thing of peer 0 known to peer 1, which syncs it; the commits `writes` makes on it, one per
/// entry, the wall clock moving 10 ms between them, with peer 1 given none of them.
fn carrierless(writes: Vec<Mutate>) -> (LocalPeer, Tid, Vec<osis_engine::local_peer::Package>) {
    let mut lp = net(2, 0);
    let t = new_shared(&mut lp, 0);
    sync(&mut lp, 0, 1);
    let mut out = Vec::new();
    for w in writes {
        lp.advance(10);
        let mut m = Mutation::new();
        w(&mut m, t);
        let id = lp.peers[0].commit(m).unwrap().unwrap();
        out.push(package_for(&mut lp, 0, 1, id));
    }
    (lp, t, out)
}

type Mutate = Box<dyn Fn(&mut Mutation, Tid)>;

/// A commit writing `GONE` (under purge-by `r`, when given) and, when `reg`, `REG`.
fn mixed(gone: &'static str, reg: Option<&'static str>, r: Option<PurgeBy>) -> Mutate {
    Box::new(move |m, t| {
        if let Some(r) = r {
            m.purge_by(t, &GONE, r).unwrap();
        }
        m.set(t, &GONE, &s(gone)).unwrap();
        if let Some(v) = reg {
            m.set(t, &REG, &s(v)).unwrap();
        }
    })
}

/// Purgeable by any writer (`GONE` is purged on replace by `test_setting`).
fn by_writer() -> Option<PurgeBy> {
    Some(PurgeBy::Writer)
}

fn reg_only(p: &osis_engine::local_peer::Package) -> Vec<u8> {
    let b = CommitBlob::decode(&p.bytes).unwrap();
    let h = b.header.clone();
    only(&p.bytes, &h, |_, a| a == "t:reg.0")
}

// spec/commits.md §4, spec/history.md §2: a commit whose author may not write, one part withheld under purge on replace,
// gains nothing by it: the part held applies invalid, as does a later write. No setting governs
// fixed retention: a role-class part is never under purge on replace.
#[test]
fn forged_purge_on_replace_class_gives_no_rights() {
    let mut lp = net(3, 0);
    let t = new_shared(&mut lp, 0);
    let w = lp.peers[2].engine.tid();
    set_grant(&mut lp.peers[0].engine, t, w, Some(grant(osis_base::Role::Write)), None);
    sync(&mut lp, 0, 1);
    sync(&mut lp, 0, 2);
    sync(&mut lp, 2, 1);
    // peer 1 knows of peer 2's removal, peer 2 does not: it writes a part it withholds under at
    // most 0 with a part on `REG`, then a later write on `GONE`, both invalid at peer 1
    lp.advance(10);
    set_grant(&mut lp.peers[0].engine, t, w, None, None);
    sync(&mut lp, 0, 1);
    lp.advance(10);
    let mut m = Mutation::new();
    mixed("forged", Some("forged"), by_writer())(&mut m, t);
    let forged = lp.peers[2].commit(m).unwrap().unwrap();
    let pk = package_for(&mut lp, 2, 1, forged);
    lp.advance(10);
    let mut m = Mutation::new();
    mixed("later", None, None)(&mut m, t);
    let later = lp.peers[2].commit(m).unwrap().unwrap();
    let pl = package_for(&mut lp, 2, 1, later);
    lp.peers[1].receive(&reg_only(&pk), Vec::new()).unwrap();
    lp.deliver(1, &pl).unwrap();
    lp.peers[1].reexamine().unwrap();
    let e = &mut lp.peers[1].engine;
    assert!(e.pending().is_empty(), "{:?}", e.pending());
    assert_eq!(e.get(&t, &ak("t:reg.0")).unwrap(), Some(s("new")), "the part stays invalid");
    assert_eq!(e.get(&t, &ak("t:gone.0")).unwrap(), None, "so does the later write");
    assert!(osis_commit::retention::fixed_purge_by("roles.0").is_some());
}

/// As node-sync's `drop_covered` for a right holder past keep at least (the bodies here are
/// `by: writer` with no keep at least): every body of `(t, a)` snapshot `s` covers. How many.
fn drop_covered_by(e: &mut osis_engine::Engine, s: &osis_base::CommitId, t: &Tid, a: &osis_base::Ak) -> usize {
    let held: Vec<osis_base::CommitId> = e.core.ix.by_aspect.get(&(*t, a.clone())).into_iter().flatten().map(|x| x.1).collect();
    let mut n = 0;
    for c in held {
        if c != *s && e.body_not_dropped(&c, t, a) && e.covered(s, &c, t, a).unwrap() == Some(true) {
            e.drop_body(&c, t, a).unwrap();
            n += 1;
        }
    }
    n
}

/// `n` peers; peer 0's new thing `t`, peer 1 granted write on it (`writer`), all synced: built
/// once per `n` (`LocalPeer::cached`).
fn one_writer(n: usize) -> (LocalPeer, Tid) {
    LocalPeer::cached(&format!("waits::one_writer/{n}"), || {
        let mut lp = net(n, 0);
        let t = new_thing(&mut lp, 0);
        share(&mut lp, 0, t);
        writer(&mut lp, t, 1);
        lp.sync_all().unwrap();
        (lp, t)
    })
}

/// Peer 0 inserts `items` at the start of list `a` on `t`, expiring at T0 + 1 h.
fn put_expiring(lp: &mut LocalPeer, t: Tid, a: &osis_schema::Aspect<Value>, items: &[&str]) -> osis_base::CommitId {
    let mut m = Mutation::new();
    m.expires(t, a, Time(T0.0 + 3_600_000)).unwrap();
    m.op(t, a, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Insert { at: 0, items: items.iter().map(|x| s(x)).collect() } }).unwrap();
    lp.peers[0].commit(m).unwrap().unwrap()
}

/// `one_writer(3)` with `put_expiring` of "hello" in `t:list.0`, synced: built once.
fn hello_synced() -> (LocalPeer, Tid) {
    LocalPeer::cached("waits::hello_synced", || {
        let (mut lp, t) = one_writer(3);
        put_expiring(&mut lp, t, &LIST, &["hello"]);
        lp.sync_all().unwrap();
        (lp, t)
    })
}

/// Gives peer `to` of `lp` write on `t` and every commit of peer 0.
fn writer(lp: &mut LocalPeer, t: Tid, to: usize) {
    let w = lp.peers[to].engine.tid();
    set_grant(&mut lp.peers[0].engine, t, w, Some(grant(osis_base::Role::Write)), None);
    sync(lp, 0, to);
}

// spec/history.md §5, spec/crdt.md §8 (Values): a snapshot lists
// a live expiring part this node never received, carrying none of its value, as a holder's does:
// the part stays to join when it comes, before its T.
#[test]
fn expiring_part_stays_to_join_past_snapshot() {
    let far = T0.0 + 3_600_000;
    let put = move |k: &'static str, reg: bool, exp: bool| -> Mutate {
        Box::new(move |m, t| {
            let map = ak("t:gonemap.0");
            m.purge_by(t, &map, by_writer().unwrap()).unwrap();
            if exp {
                m.expires(t, &map, Time(far)).unwrap();
            }
            m.op(t, &map, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(s(k))], op: osis_crdt::Op::Set(s("v")) }).unwrap();
            if reg {
                m.set(t, &REG, &s("1")).unwrap();
                // one expiry per commit (spec/history.md §9)
                if exp {
                    m.expires(t, &REG, Time(far)).unwrap();
                }
            }
        })
    };
    for holders in [true, false] {
        let map = ak("t:gonemap.0");
        let (mut lp, t, c) = carrierless(vec![put("a", true, true), put("b", false, false)]);
        let w = lp.peers[1].engine.tid();
        set_grant(&mut lp.peers[0].engine, t, w, Some(grant(osis_base::Role::Write)), None);
        // the grant with its secrets, not the writes (what t's unit carries)
        for pg in lp.packages_of(0, &t).unwrap().into_iter().filter(|p| c.iter().all(|x| x.id != p.id)) {
            lp.deliver(1, &pg).unwrap();
        }
        let held = holders.then(|| {
            let id = lp.peers[0].engine.snapshot(&t, &map).unwrap().unwrap();
            package_for(&mut lp, 0, 1, id)
        });
        lp.peers[1].receive(&reg_only(&c[0]), Vec::new()).unwrap();
        lp.deliver(1, &c[1]).unwrap();
        if let Some(p) = &held {
            lp.deliver(1, p).unwrap();
        }
        lp.peers[1].reexamine().unwrap();
        assert!(lp.peers[1].engine.pending().is_empty());
        let e = &mut lp.peers[1].engine;
        let snap = match &held {
            Some(p) => p.id,
            None => e.snapshot(&t, &map).unwrap().unwrap(),
        };
        assert_eq!(e.covered(&snap, &c[0].id, &t, &map).unwrap(), Some(false), "holder's: {holders}");
        drop_covered_by(e, &snap, &t, &map);
        lp.deliver(1, &c[0]).unwrap();
        assert_eq!(lp.peers[1].engine.get(&t, &map).unwrap(), lp.peers[0].engine.get(&t, &map).unwrap(), "holder's: {holders}");
    }
}

// spec/crdt.md §4.7, §5.6 Live: a map entry an expiring delta created goes past T with another
// writer's later lasting put on its key (a put on a live key writes into the entry), whatever the
// arrival order, under purge on replace: the put reads as at a node that never held the entry.
#[test]
fn expired_entry_takes_nested_write_alike() {
    let map = ak("t:gonemap.0");
    let r = by_writer().unwrap();
    let mut lp = net(4, 0);
    let t = new_thing(&mut lp, 0);
    for i in 1..4 {
        writer(&mut lp, t, i);
    }
    for (a, b) in [(0, 1), (1, 0), (0, 2), (0, 3), (1, 2), (1, 3)] {
        sync(&mut lp, a, b);
    }
    let put = |v: &str| osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(s("k"))], op: osis_crdt::Op::Set(s(v)) };
    let mut m = Mutation::new();
    m.purge_by(t, &map, r).unwrap();
    m.expires(t, &map, Time(T0.0 + 3_600_000)).unwrap();
    m.op(t, &map, put("a")).unwrap();
    let c1 = lp.peers[0].commit(m).unwrap().unwrap();
    let p1 = package_for(&mut lp, 0, 1, c1);
    lp.deliver(1, &p1).unwrap();
    let mut m = Mutation::new();
    m.purge_by(t, &map, r).unwrap();
    m.op(t, &map, put("b")).unwrap();
    let c2 = lp.peers[1].commit(m).unwrap().unwrap();
    assert_eq!(lp.peers[1].engine.header(&c2).unwrap().expires, None, "the put's own expiry");
    let p2 = package_for(&mut lp, 1, 2, c2);
    lp.deliver(2, &p1).unwrap();
    lp.deliver(2, &p2).unwrap();
    lp.deliver(3, &p2).unwrap();
    lp.deliver(3, &p1).unwrap();
    for p in [2, 3] {
        lp.peers[p].clock.advance(2 * 3_600_000);
        lp.peers[p].tick().unwrap();
    }
    assert_eq!(lp.peers[2].engine.get(&t, &map).unwrap(), lp.peers[3].engine.get(&t, &map).unwrap());
    assert_eq!(lp.peers[2].engine.get(&t, &map).unwrap(), Some(osis_base::Value::Map(Default::default())), "the put goes with the entry");
}

// spec/commits.md §4: a creation record applies alone: the thing's next commit shows, and the part away holds only its own commit.
#[test]
fn creation_record_applies_alone() {
    let mut lp = net(2, 0);
    let mut m = Mutation::new();
    let me = lp.peers[0].engine.tid();
    let t = lp.peers[0].engine.new_thing(&mut m, me);
    m.set(t, &REG, &s("first")).unwrap();
    let c1 = lp.peers[0].commit(m).unwrap().unwrap();
    lp.share(0, t);
    lp.peers[0].clock.advance(10);
    let mut m = Mutation::new();
    m.set(t, &TAGS, &Value::Set([s("a")].into_iter().collect())).unwrap();
    let c2 = lp.peers[0].commit(m).unwrap().unwrap();
    // what t's unit carries: peer 1's grant waits for t's record
    let pks = lp.packages_of(0, &t).unwrap();
    for pk in pks.iter().filter(|p| p.id != c1 && p.id != c2) {
        lp.deliver(1, pk).unwrap();
    }
    let h = lp.peers[0].engine.header(&c1).unwrap();
    let pk1 = pks.iter().find(|p| p.id == c1).unwrap();
    let record = only(&pk1.bytes, &h, |_, a| a == "created.0");
    let e = &mut lp.peers[1].engine;
    assert!(matches!(e.ingest(&record, Vec::new()).unwrap(), Ingested::Applied(_)));
    e.ingest(&pks.iter().find(|p| p.id == c2).unwrap().bytes, Vec::new()).unwrap();
    assert!(e.get(&t, &ak("t:tags.0")).unwrap().is_some(), "the next commit shows");
    assert_eq!(e.get(&t, &ak("t:reg.0")).unwrap(), None);
    // the rest of it on t joins when it comes (t's unit carries no part on peer 0's node
    // root)
    lp.peers[1].receive(&only(&pk1.bytes, &h, |x, _| x == t), Vec::new()).unwrap();
    let e = &mut lp.peers[1].engine;
    assert_eq!(e.get(&t, &ak("t:reg.0")).unwrap(), Some(s("first")));
    assert!(e.pending().is_empty(), "{:?}", e.pending());
}

// spec/commits.md §4: a creation record applied alone, then the thing's other part, then the rest
// of the commit: each joins as it comes, the commit's other thing synced or not.
#[test]
fn creation_record_then_the_rest_join() {
    let mut lp = net(2, 0);
    let u = new_shared(&mut lp, 0);
    let mut m = Mutation::new();
    let me = lp.peers[0].engine.tid();
    let t = lp.peers[0].engine.new_thing(&mut m, me);
    m.set(t, &REG, &s("t")).unwrap();
    m.set(u, &REG, &s("u")).unwrap();
    let c = lp.peers[0].commit(m).unwrap().unwrap();
    lp.share(0, t);
    // what t's and u's units carry (peer 1's grant on t waits for t's record)
    let pks: Vec<_> = lp.packages_of(0, &t).unwrap().into_iter().chain(lp.packages_of(0, &u).unwrap()).collect();
    for pk in pks.iter().filter(|p| p.id != c) {
        lp.deliver(1, pk).unwrap();
    }
    let h = lp.peers[0].engine.header(&c).unwrap();
    // its parts on t and u, which their units carry (`only` picks them)
    let pk = &lp.peers[0].engine.package(&c).unwrap().unwrap();
    let e = &mut lp.peers[1].engine;
    assert!(matches!(e.ingest(&only(&pk.bytes, &h, |x, a| x == t && a == "created.0"), Vec::new()).unwrap(), Ingested::Applied(_)));
    let r = e.ingest(&only(&pk.bytes, &h, |x, a| x == t && a != "created.0"), Vec::new()).unwrap();
    assert_eq!(r, Ingested::Applied(c));
    assert_eq!(e.get(&t, &ak("t:reg.0")).unwrap(), Some(s("t")));
    assert_eq!(e.get(&u, &ak("t:reg.0")).unwrap(), Some(s("new")), "the synced thing's part is away");
    e.ingest(&only(&pk.bytes, &h, |x, _| x == t || x == u), Vec::new()).unwrap();
    assert_eq!(e.get(&t, &ak("t:reg.0")).unwrap(), Some(s("t")));
    assert_eq!(e.get(&u, &ak("t:reg.0")).unwrap(), Some(s("u")));
    assert!(e.pending().is_empty(), "{:?}", e.pending());
}

// spec/commits.md §4 (a waiting part waits alone): a page away holds back only its part, not the thing's
// other part, synced or not. spec/crdt.md §8, spec/commits.md §1: a delta above PAGE_TARGET pages;
// its pages travel as blobs its delta links and the receiver applies it identically.
#[test]
fn pages_away_hold_back_only_their_part() {
    let map: osis_base::ValueMap = (0..2000).map(|i| (Value::Str(format!("key {i:05}")), Value::Str("v".repeat(60)))).collect();
    for synced in [false, true] {
        let mut lp = net_one(2); // 1 a node of 0's account
        let t = new_thing(&mut lp, 0);
        sync(&mut lp, 0, 1);
        let mut m = Mutation::new();
        m.set(t, &REG, &s("r")).unwrap();
        m.set(t, &BIG, &Value::Map(map.clone())).unwrap();
        let id = lp.peers[0].commit(m).unwrap().unwrap();
        assert!(!linked_blobs(&mut lp.peers[0].engine, &id).is_empty(), "paged delta links its pages");
        let pk = package_for(&mut lp, 0, 1, id);
        assert!(!pk.blobs.is_empty(), "paged");
        let e = &mut lp.peers[1].engine;
        let r = e.ingest(&pk.bytes, Vec::new()).unwrap();
        assert_eq!(r, Ingested::Applied(id), "synced {synced}");
        assert_eq!(e.get(&t, &ak("t:reg.0")).unwrap(), Some(s("r")), "synced {synced}");
        assert_eq!(e.pending(), vec![(id, Reason::WaitBlobs)]);
        assert_eq!(e.get_typed(&t, &BIG).unwrap(), None);
        e.put_blobs(pk.blobs.clone()).unwrap();
        e.reexamine().unwrap();
        assert_eq!(e.get_typed(&t, &BIG).unwrap(), Some(Value::Map(map.clone())));
        assert!(e.pending().is_empty(), "{:?}", e.pending());
        let big = ak("t:big.0");
        assert_eq!(lp.peers[0].engine.state(&t, &big).unwrap(), lp.peers[1].engine.state(&t, &big).unwrap(), "applied identically");
    }
}

// spec/commits.md §4 (Pending storage): 2, removed unknowingly, writes a paged part and a plain
// one; at 1 the plain part joins and the paged one waits for its pages in the stored copy. The
// removal coming drops the missing part as invalid: the copy brings nothing more, so it goes.
#[test]
fn a_copy_whose_waiting_part_drops_as_invalid_goes() {
    let map: osis_base::ValueMap = (0..2000).map(|i| (Value::Str(format!("key {i:05}")), Value::Str("v".repeat(60)))).collect();
    let mut lp = net(3, 0);
    let t = new_shared(&mut lp, 0);
    let w = lp.peers[2].engine.tid();
    set_grant(&mut lp.peers[0].engine, t, w, Some(grant(osis_base::Role::Write)), None);
    sync(&mut lp, 0, 1);
    sync(&mut lp, 0, 2);
    lp.advance(10);
    set_grant(&mut lp.peers[0].engine, t, w, None, None);
    lp.advance(10);
    let mut m = Mutation::new();
    m.set(t, &REG, &s("forged")).unwrap();
    m.set(t, &BIG, &Value::Map(map)).unwrap();
    let id = lp.peers[2].commit(m).unwrap().unwrap();
    let pk = package_for(&mut lp, 2, 1, id);
    assert!(!pk.blobs.is_empty(), "paged");
    let e = &mut lp.peers[1].engine;
    assert_eq!(e.ingest(&pk.bytes, Vec::new()).unwrap(), Ingested::Applied(id));
    assert_eq!(e.pending(), vec![(id, Reason::WaitBlobs)]);
    sync(&mut lp, 0, 1);
    let e = &mut lp.peers[1].engine;
    assert_eq!(e.get(&t, &ak("t:reg.0")).unwrap(), Some(s("new")), "invalid now");
    assert!(e.pending().is_empty(), "{:?}", e.pending());
}

// spec/commits.md §4: a commit across things, one thing's part away: the other part shows; the
// part away joins when it comes.
#[test]
fn cross_thing_part_shows() {
    let read = || {
        let mut lp = net(2, 0);
        let (t, u) = (new_shared(&mut lp, 0), new_shared(&mut lp, 0));
        sync(&mut lp, 0, 1);
        let mut m = Mutation::new();
        m.set(t, &REG, &s("t")).unwrap();
        m.set(u, &REG, &s("u")).unwrap();
        let id = lp.peers[0].commit(m).unwrap().unwrap();
        let h = lp.peers[0].engine.header(&id).unwrap();
        let pk = package_for(&mut lp, 0, 1, id);
        let e = &mut lp.peers[1].engine;
        e.ingest(&only(&pk.bytes, &h, |x, _| x == t), Vec::new()).unwrap();
        let away = e.get(&t, &ak("t:reg.0")).unwrap();
        e.ingest(&pk.bytes, Vec::new()).unwrap();
        (away, e.get(&t, &ak("t:reg.0")).unwrap(), e.get(&u, &ak("t:reg.0")).unwrap())
    };
    assert_eq!(read(), (Some(s("t")), Some(s("t")), Some(s("u"))));
}

// spec/crdt.md §4.7, §5.7 Live: an expiring list element whose content another lasting write replaced
// whole goes past T, that write with it (no creation, no live element), rebuilt and at a late node
// holding a snapshot alike.
#[test]
fn list_element_overwritten_goes_past_expiry() {
    let k = ak("t:list.0");
    let mut lp = net(2, 0);
    let t = new_shared(&mut lp, 0);
    let mut obs = reader(&mut lp, 0, t, 0x7a06);
    writer(&mut lp, t, 1);
    for (a, b) in [(0, 1), (1, 0)] {
        sync(&mut lp, a, b);
    }
    put_expiring(&mut lp, t, &LIST, &["hello"]);
    sync(&mut lp, 0, 1);
    lp.advance(10);
    let mut m = Mutation::new();
    m.op(t, &LIST, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Index(0)], op: osis_crdt::Op::Set(s("edited")) }).unwrap();
    lp.peers[1].commit(m).unwrap().unwrap();
    lp.advance(2 * 3_600_000);
    lp.peers[1].tick().unwrap();
    let edited = Some(Value::List(Vec::new()));
    assert_eq!(lp.peers[1].engine.get(&t, &k).unwrap(), edited);
    lp.peers[1].engine.rebuild_index().unwrap();
    assert_eq!(lp.peers[1].engine.get(&t, &k).unwrap(), edited, "rebuilt");
    // past T, a snapshot carries the edit alone to a node without the expired commit
    lp.peers[1].engine.snapshot(&t, &k).unwrap().unwrap();
    let mut late = fresh_copy(&mut obs, lp.peers[1].engine.now());
    for pk in &packages_for_peer(&mut lp, 1, &mut late) {
        late.receive(&pk.bytes, pk.blobs.clone()).unwrap();
    }
    assert_eq!(late.engine.get(&t, &k).unwrap(), edited, "a late node");
}

// spec/crdt.md §4.7: a snapshot written before T carries no write of the expiring delta: a holder
// of the body reads it until T, whichever came first, and past T the list goes.
#[test]
fn list_element_stays_beside_snapshot_before_expiry() {
    let k = ak("t:list.0");
    let (mut lp, t) = hello_synced();
    lp.advance(10);
    lp.peers[1].engine.snapshot(&t, &k).unwrap().unwrap();
    lp.sync_all().unwrap();
    let shown = Some(Value::List(vec![s("hello")]));
    for i in 0..3 {
        assert_eq!(lp.peers[i].engine.get(&t, &k).unwrap(), shown, "peer {i}");
    }
    lp.advance(2 * 3_600_000);
    for i in 0..3 {
        lp.peers[i].tick().unwrap();
        assert_eq!(lp.peers[i].engine.get(&t, &k).unwrap(), None, "peer {i} past T");
    }
}

// spec/crdt.md §4.7, §5.7 Live: a purge of a list element's creation takes the element: another
// writer's edit in it stays held but shows nothing, whichever of the request, the creation and the
// edit arrives first.
#[test]
fn purged_list_element_takes_edit_in_any_order() {
    let k = ak("t:list.0");
    let mut lp = net(3, 0);
    let t = new_shared(&mut lp, 0);
    let w = lp.peers[1].engine.tid();
    set_grant(&mut lp.peers[0].engine, t, w, Some(grant(osis_base::Role::Write)), None);
    lp.sync_all().unwrap();
    lp.advance(5);
    let mut m = Mutation::new();
    m.op(t, &LIST, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Insert { at: 0, items: vec![s("hello")] } }).unwrap();
    let c = lp.peers[1].commit(m).unwrap().unwrap();
    sync(&mut lp, 1, 0);
    lp.advance(5);
    let mut m = Mutation::new();
    m.op(t, &LIST, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Index(0)], op: osis_crdt::Op::Set(s("edited")) }).unwrap();
    let e = lp.peers[0].commit(m).unwrap().unwrap();
    lp.advance(5);
    let mut m = Mutation::new();
    m.purge_commit(c, t, k.clone());
    m.set(t, &REG, &s("beside")).unwrap();
    let p = lp.peers[0].commit(m).unwrap().unwrap();
    let body = lp.peers[1].engine.package(&c).unwrap().unwrap();
    let edit = lp.peers[0].engine.package(&e).unwrap().unwrap();
    let request = lp.peers[0].engine.package(&p).unwrap().unwrap();
    // a fresh reader of t, handed what t's unit carries
    let mut fresh = lp.fresh_reader(0, t, 0x7a1c);
    let rest: Vec<_> = lp.packages_to_peer(0, &mut fresh).unwrap().into_iter().filter(|q| ![c, e, p].contains(&q.id)).collect();
    let mut digests = Vec::new();
    for order in [[&body, &edit, &request], [&request, &edit, &body], [&request, &body, &edit], [&edit, &request, &body]] {
        let mut q = fresh.copy().unwrap();
        for x in &rest {
            q.receive(&x.bytes, x.blobs.clone()).unwrap();
        }
        for x in order {
            q.receive(&x.bytes, x.blobs.clone()).unwrap();
        }
        assert_eq!(q.engine.get(&t, &k).unwrap(), Some(Value::List(Vec::new())));
        digests.push(q.engine.state_bytes(&t, &k).unwrap());
    }
    assert!(digests.iter().all(|d| *d == digests[0]), "{digests:?}");
}

// spec/crdt.md §4.6, §4.7, §5.7 Live: an un-merge past T rebuilds the state from the bodies held
// without the gone writes: the expired elements stay gone, the one another writer edited too.
#[test]
fn expired_list_element_stays_gone_through_unmerge() {
    let k = ak("t:list.0");
    let mut lp = net(3, 0);
    let t = new_thing(&mut lp, 0);
    writer(&mut lp, t, 1);
    writer(&mut lp, t, 2);
    lp.sync_all().unwrap();
    put_expiring(&mut lp, t, &LIST, &["hello", "kept"]);
    lp.sync_all().unwrap();
    lp.advance(10);
    let mut m = Mutation::new();
    m.op(t, &LIST, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Index(0)], op: osis_crdt::Op::Set(s("edited")) }).unwrap();
    lp.peers[1].commit(m).unwrap().unwrap();
    lp.sync_all().unwrap();
    lp.advance(10);
    // a writer about to go, not told it has: its write is un-merged past T
    let x = lp.peers[2].engine.tid();
    let d = set_grant(&mut lp.peers[0].engine, t, x, None, None);
    lp.advance(10);
    let mut m = Mutation::new();
    m.op(t, &LIST, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Insert { at: 0, items: vec![s("late")] } }).unwrap();
    let bad = lp.peers[2].commit(m).unwrap().unwrap();
    let pk = lp.peers[2].engine.package(&bad).unwrap().unwrap();
    lp.deliver(1, &pk).unwrap();
    assert_eq!(lp.peers[1].engine.get(&t, &k).unwrap(), Some(Value::List(vec![s("late"), s("edited"), s("kept")])));
    lp.advance(2 * 3_600_000);
    lp.peers[1].tick().unwrap();
    assert_eq!(lp.peers[1].engine.get(&t, &k).unwrap(), Some(Value::List(vec![s("late")])));
    let pk = lp.peers[0].engine.package(&d).unwrap().unwrap();
    lp.deliver(1, &pk).unwrap();
    assert_eq!(lp.peers[1].engine.get(&t, &k).unwrap(), Some(Value::List(Vec::new())), "un-merged");
}

// spec/crdt.md §8 (Values: a snapshot without an expiry carries none of a delta with an expiry),
// spec/validity.md §2.6: a snapshot from past T, carrying a lasting element anchored at the
// expired one, joins at a node before T still holding the expiring body: the expiring element reads
// there beside it until its own T, then the lasting one alone.
#[test]
fn snapshot_past_expiry_beside_body() {
    let k = ak("t:list.0");
    let (mut lp, t) = hello_synced();
    let mut m = Mutation::new();
    m.op(t, &LIST, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Insert { at: 1, items: vec![s("kept")] } }).unwrap();
    lp.peers[1].commit(m).unwrap().unwrap();
    lp.peers[1].clock.advance(3_600_000 + 1_000);
    lp.peers[2].clock.advance(3_600_000 - 1_000);
    lp.peers[1].tick().unwrap();
    let c = lp.peers[1].engine.snapshot(&t, &k).unwrap().unwrap();
    let pk = lp.peers[1].engine.package(&c).unwrap().unwrap();
    lp.peers[2].drain_events();
    lp.deliver(2, &pk).unwrap();
    lp.peers[2].reexamine().unwrap();
    assert_eq!(lp.peers[2].engine.get(&t, &k).unwrap(), Some(Value::List(vec![s("hello"), s("kept")])));
    lp.peers[2].clock.advance(2_000);
    lp.peers[2].tick().unwrap();
    assert_eq!(lp.peers[2].engine.get(&t, &k).unwrap(), Some(Value::List(vec![s("kept")])), "past its own T");
    assert_eq!(lp.peers[2].engine.state_bytes(&t, &k).unwrap(), lp.peers[1].engine.state_bytes(&t, &k).unwrap(), "as the snapshot's writer holds it");
}

// spec/crdt.md §5.7 Live, §4.7: an expiring list element is a function of the commits held: another
// writer's edit in it arriving first or last, before or after T, reads and holds alike, and goes
// from the read with it past T.
#[test]
fn list_element_expiry_in_any_order() {
    let k = ak("t:list.0");
    let (mut lp, t) = one_writer(2);
    let put = put_expiring(&mut lp, t, &LIST, &["hello"]);
    sync(&mut lp, 0, 1);
    lp.advance(10);
    let mut m = Mutation::new();
    m.op(t, &LIST, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Index(0)], op: osis_crdt::Op::Set(s("edited")) }).unwrap();
    let edit = lp.peers[1].commit(m).unwrap().unwrap();
    // a fresh reader of t, handed what t's unit carries
    let mut fresh = lp.fresh_reader(0, t, 0x7a08);
    sync(&mut lp, 0, 1);
    let pks = lp.packages_to_peer(1, &mut fresh).unwrap();
    let (a, b) = (pks.iter().find(|p| p.id == put).unwrap(), pks.iter().find(|p| p.id == edit).unwrap());
    let rest: Vec<_> = pks.iter().filter(|p| p.id != put && p.id != edit).collect();
    let mut digests = Vec::new();
    for (first, second, past) in [(a, b, false), (b, a, false), (a, b, true), (b, a, true)] {
        let mut p = fresh.copy().unwrap();
        for x in &rest {
            p.receive(&x.bytes, x.blobs.clone()).unwrap();
        }
        p.receive(&first.bytes, first.blobs.clone()).unwrap();
        if past {
            p.clock.advance(2 * 3_600_000);
            p.tick().unwrap();
        }
        p.receive(&second.bytes, second.blobs.clone()).unwrap();
        if !past {
            assert_eq!(p.engine.get(&t, &k).unwrap(), Some(Value::List(vec![s("edited")])));
            p.clock.advance(2 * 3_600_000);
            p.tick().unwrap();
        }
        assert_eq!(p.engine.get(&t, &k).unwrap(), Some(Value::List(Vec::new())), "past {past}");
        digests.push(p.engine.state_bytes(&t, &k).unwrap());
    }
    assert!(digests.iter().all(|d| *d == digests[0]), "{digests:?}");
}

// spec/sync-compaction.md §1, spec/crdt.md §4.8: an edit into an entry a removal or a `replace` of the map
// ended is hidden, not dead, until a compacting writer's sweep: then a snapshot carries neither its
// value nor the key, reads are unchanged, and its body goes under purge on replace while kept
// history keeps it.
#[test]
fn hidden_write_goes_at_compaction() {
    for (aspect, replace) in [(GONEMAP, false), (GONEMAP, true), (KEPTMAP, true)] {
        let k = aspect.name();
        let (mut lp, t) = one_writer(2);
        let op = |lp: &mut LocalPeer, i: usize, path: Vec<osis_crdt::PathSeg>, op: osis_crdt::Op| {
            let mut m = Mutation::new();
            m.op(t, &aspect, osis_crdt::PathOp { path, op }).unwrap();
            lp.peers[i].commit(m).unwrap().unwrap()
        };
        let key = || vec![osis_crdt::PathSeg::Key(s("SECRETKEY"))];
        op(&mut lp, 0, key(), osis_crdt::Op::Set(s("first")));
        lp.sync_all().unwrap();
        lp.advance(10);
        let after = if replace { Value::Map([(s("other"), s("x"))].into_iter().collect()) } else { Value::Map(Default::default()) };
        op(&mut lp, 0, vec![], if replace { osis_crdt::Op::Replace(after.clone()) } else { osis_crdt::Op::Remove(s("SECRETKEY")) });
        lp.advance(10);
        let edit = op(&mut lp, 1, key(), osis_crdt::Op::Set(s("HIDDENVAL")));
        // peer 0 holds the edit before peer 1 learns of the removal
        let pk = lp.peers[1].engine.package(&edit).unwrap().unwrap();
        lp.deliver(0, &pk).unwrap();
        let what = format!("{} replace {replace}", k.as_str());
        assert_eq!(lp.peers[0].engine.get(&t, &k).unwrap(), Some(after.clone()), "{what}");
        let carries = |lp: &mut LocalPeer, what: &[u8]| {
            let c = lp.peers[0].engine.snapshot(&t, &k).unwrap().unwrap();
            let pk = lp.peers[0].engine.package(&c).unwrap().unwrap();
            std::iter::once(&pk.bytes).chain(pk.blobs.iter().map(|(_, b)| b)).any(|b| b.windows(what.len()).any(|x| x == what))
        };
        assert!(!carries(&mut lp, b"HIDDENVAL"), "{what}: the value in a snapshot");
        assert!(!carries(&mut lp, b"SECRETKEY"), "{what}: the removed key in a snapshot");
        let kept = aspect.name() == KEPTMAP.name();
        assert_eq!(lp.peers[0].engine.body_not_dropped(&edit, &t, &k), kept, "{what}: the body covered, or kept as history");
        assert_eq!(lp.peers[0].engine.get(&t, &k).unwrap(), Some(after.clone()), "{what}");
        // the sweep is an ordinary commit: another holder reads and drops alike
        lp.sync_all().unwrap();
        assert_eq!(lp.peers[1].engine.body_not_dropped(&edit, &t, &k), kept, "{what}: the body at another holder");
        assert_eq!(lp.peers[1].engine.get(&t, &k).unwrap(), Some(after), "{what}");
    }
}

// spec/sync-compaction.md §1 (sweep): a creation is dead when a held valid snapshot's `Frontiers` reach its delta: a
// node that never received the entry's creation, holding a snapshot past it and an edit into it,
// sweeps the edit; without the snapshot it keeps it (the creation may arrive).
#[test]
fn sweep_by_a_snapshots_frontier() {
    let k = GONEMAP.name();
    for with_snapshot in [false, true] {
        let (mut lp, t) = one_writer(3);
        writer(&mut lp, t, 2);
        lp.sync_all().unwrap();
        let op = |lp: &mut LocalPeer, i: usize, path: Vec<osis_crdt::PathSeg>, op: osis_crdt::Op| {
            let mut m = Mutation::new();
            m.op(t, &GONEMAP, osis_crdt::PathOp { path, op }).unwrap();
            lp.peers[i].commit(m).unwrap().unwrap()
        };
        let key = || vec![osis_crdt::PathSeg::Key(s("SECRETKEY"))];
        // peer 0's entry reaches peer 1 only
        let put = op(&mut lp, 0, key(), osis_crdt::Op::Set(s("first")));
        let pk = lp.peers[0].engine.package(&put).unwrap().unwrap();
        lp.deliver(1, &pk).unwrap();
        lp.advance(10);
        let after = Value::Map([(s("other"), s("x"))].into_iter().collect());
        let over = op(&mut lp, 0, vec![], osis_crdt::Op::Replace(after.clone()));
        lp.advance(10);
        let edit = op(&mut lp, 1, key(), osis_crdt::Op::Set(s("HIDDENVAL")));
        let snap = lp.peers[0].engine.snapshot(&t, &k).unwrap().unwrap();
        let what = format!("snapshot {with_snapshot}");
        let deliver = |lp: &mut LocalPeer, from: usize, c: &osis_base::CommitId| {
            let pk = lp.peers[from].engine.package(c).unwrap().unwrap();
            lp.deliver(2, &pk).unwrap();
        };
        if with_snapshot {
            deliver(&mut lp, 0, &snap);
        } else {
            deliver(&mut lp, 0, &over);
        }
        deliver(&mut lp, 1, &edit);
        let e = &mut lp.peers[2].engine;
        assert!(!e.body_not_dropped(&put, &t, &k), "{what}: the creation's body never here");
        assert_eq!(e.get(&t, &k).unwrap(), Some(after.clone()), "{what}");
        let n = e.commit_ids().len();
        let mine = e.snapshot(&t, &k).unwrap().unwrap();
        assert_eq!(e.commit_ids().len(), n + 1 + usize::from(with_snapshot), "{what}: a sweep only past the snapshot");
        assert_eq!(e.get(&t, &k).unwrap(), Some(after.clone()), "{what}");
        let pk = e.package(&mine).unwrap().unwrap();
        let carries = std::iter::once(&pk.bytes).chain(pk.blobs.iter().map(|(_, b)| b)).any(|b| b.windows(9).any(|x| x == b"HIDDENVAL"));
        assert_eq!(carries, !with_snapshot, "{what}: the hidden value in the snapshot");
    }
}

// spec/sync-compaction.md §1: a sweep's lookups are per hidden record (the creating delta of each record
// lacking its creation), none for live ones; its walk is the state's, as the snapshot's.
#[test]
fn sweep_counts_hidden_records() {
    let k = ak("t:big.0");
    let counts = |n: usize| {
        let (mut lp, t) = one_writer(2);
        let keys: Vec<Value> = (0..n).map(|i| s(&format!("k{i}"))).collect();
        let mut m = Mutation::new();
        for key in &keys {
            m.op(t, &BIG, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(key.clone())], op: osis_crdt::Op::Set(s("a")) }).unwrap();
        }
        lp.peers[0].commit(m).unwrap().unwrap();
        lp.sync_all().unwrap();
        lp.advance(10);
        let mut m = Mutation::new();
        m.op(t, &BIG, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Replace(Value::Map(keys.iter().map(|k| (k.clone(), s("live"))).collect())) }).unwrap();
        lp.peers[0].commit(m).unwrap().unwrap();
        lp.advance(10);
        let mut m = Mutation::new();
        for key in &keys {
            m.op(t, &BIG, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(key.clone())], op: osis_crdt::Op::Set(s("b")) }).unwrap();
        }
        let edit = lp.peers[1].commit(m).unwrap().unwrap();
        let pk = lp.peers[1].engine.package(&edit).unwrap().unwrap();
        lp.deliver(0, &pk).unwrap();
        let want = lp.peers[0].engine.get(&t, &k).unwrap();
        let commits = lp.peers[0].engine.commit_ids().len();
        osis_base::costs::take();
        lp.peers[0].engine.snapshot(&t, &k).unwrap().unwrap();
        let looked = osis_base::costs::take().iter().find(|x| x.0 == "sweep: reflected").map_or(0, |x| x.2);
        assert_eq!(lp.peers[0].engine.commit_ids().len(), commits + 2, "a sweep and the snapshot");
        assert_eq!(lp.peers[0].engine.get(&t, &k).unwrap(), want);
        // again: n live entries, nothing hidden
        osis_base::costs::take();
        lp.advance(10);
        lp.peers[0].engine.snapshot(&t, &k).unwrap().unwrap();
        let again = osis_base::costs::take().iter().find(|x| x.0 == "sweep: reflected").map_or(0, |x| x.2);
        (looked, again)
    };
    // twice per hidden record: the probe whether to sweep, then the sweep's commit
    assert_eq!(counts(20), (40, 0));
    assert_eq!(counts(200), (400, 0));
}

// spec/sync-compaction.md §1, spec/crdt.md §4.7: a purge of an edit hidden in a removed entry leaves no key.
#[test]
fn purged_hidden_edit_leaves_no_key() {
    let (mut lp, t) = one_writer(2);
    let carries = |lp: &mut LocalPeer, k: &osis_base::Ak, what: &[u8]| {
        let c = lp.peers[0].engine.snapshot(&t, k).unwrap().unwrap();
        let pk = lp.peers[0].engine.package(&c).unwrap().unwrap();
        std::iter::once(&pk.bytes).chain(pk.blobs.iter().map(|(_, b)| b)).any(|b| b.windows(what.len()).any(|x| x == what))
    };
    let gk = ak("t:gonemap.0");
    let op = |lp: &mut LocalPeer, i: usize, path: Vec<osis_crdt::PathSeg>, op: osis_crdt::Op| {
        let mut m = Mutation::new();
        m.op(t, &GONEMAP, osis_crdt::PathOp { path, op }).unwrap();
        lp.peers[i].commit(m).unwrap().unwrap()
    };
    let key = || vec![osis_crdt::PathSeg::Key(s("KEYTWO"))];
    op(&mut lp, 0, key(), osis_crdt::Op::Set(s("first")));
    lp.sync_all().unwrap();
    lp.advance(10);
    op(&mut lp, 0, vec![], osis_crdt::Op::Remove(s("KEYTWO")));
    lp.advance(10);
    let edit = op(&mut lp, 1, key(), osis_crdt::Op::Set(s("second")));
    lp.sync_all().unwrap();
    lp.advance(10);
    let mut m = Mutation::new();
    m.purge_commit(edit, t, gk.clone());
    m.set(t, &REG, &s("beside")).unwrap();
    lp.peers[1].commit(m).unwrap().unwrap();
    lp.sync_all().unwrap();
    assert!(!carries(&mut lp, &gk, b"KEYTWO"), "the key after a purge of the edit");
}

// spec/sync-compaction.md §1: a sweep comes once for an edit hidden in a removed entry of text and not at all
// for the removal alone: a compaction does not write forever.
#[test]
fn sweep_of_removed_text_entry_ends() {
    let k = ak("t:docs.0");
    let (mut lp, t) = one_writer(2);
    let key = || vec![osis_crdt::PathSeg::Key(s("k"))];
    let op = |lp: &mut LocalPeer, i: usize, path: Vec<osis_crdt::PathSeg>, op: osis_crdt::Op| {
        let mut m = Mutation::new();
        m.op(t, &DOCS, osis_crdt::PathOp { path, op }).unwrap();
        lp.peers[i].commit(m).unwrap().unwrap();
    };
    op(&mut lp, 0, key(), osis_crdt::Op::Set(s("hello")));
    lp.sync_all().unwrap();
    lp.advance(10);
    let grew = |lp: &mut LocalPeer, i: usize| {
        let n = lp.peers[i].engine.commit_ids().len();
        lp.peers[i].engine.snapshot(&t, &k).unwrap().unwrap();
        lp.peers[i].engine.commit_ids().len() - n
    };
    op(&mut lp, 0, vec![], osis_crdt::Op::Remove(s("k")));
    assert_eq!(grew(&mut lp, 0), 1, "the removal alone: the snapshot, no sweep");
    lp.advance(10);
    op(&mut lp, 1, key(), osis_crdt::Op::Set(s("hello there")));
    lp.sync_all().unwrap();
    lp.advance(10);
    assert_eq!(grew(&mut lp, 0), 2, "a sweep and the snapshot");
    lp.sync_all().unwrap();
    for i in [0, 1, 0] {
        lp.advance(10);
        assert_eq!(grew(&mut lp, i), 1, "swept: the snapshot alone");
    }
}

// spec/sync-compaction.md §1, spec/crdt.md §3.3 rule 7: more hidden text chars than `MAX_DELTA_BARE` (a
// large undelete, over several commits, concurrent with a replace of the text) are swept over
// as many commits as that takes, each a valid writer delta, before the snapshot; the next
// snapshot finds nothing more. The same at the crdt level, fast: `sweep_is_bounded_and_finishes`.
#[test]
#[ignore = "by hand: 2^18 hidden chars, about 35 s"]
fn sweep_past_the_bare_cap() {
    let k = ak("t:text.0");
    let (mut lp, t) = one_writer(2);
    let cap = osis_base::format::MAX_DELTA_BARE as usize;
    let set = |lp: &mut LocalPeer, i: usize, v: &str| {
        let mut m = Mutation::new();
        m.set(t, &TEXT, &s(v)).unwrap();
        lp.peers[i].commit(m).unwrap().unwrap()
    };
    // history kept, so the deletes undo
    let mut m = Mutation::new();
    m.set(t, &osis_schema::core_types::RETENTION, &osis_schema::core_types::RetentionSetting::of(k.clone(), osis_schema::History::FOREVER)).unwrap();
    lp.peers[0].commit(m).unwrap().unwrap();
    // cap + 2 chars, deleted in two commits (a delete is at most the cap), both undone
    set(&mut lp, 0, &"a".repeat(cap + 2));
    lp.advance(10);
    let half = set(&mut lp, 0, &"a".repeat(cap / 2));
    lp.advance(10);
    let rest = set(&mut lp, 0, "");
    lp.sync_all().unwrap();
    lp.advance(10);
    let mut m = Mutation::new();
    m.op(t, &TEXT, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Replace(s("c")) }).unwrap();
    let over = lp.peers[1].commit(m).unwrap().unwrap();
    lp.advance(10);
    for d in [rest, half] {
        let mut m = Mutation::new();
        m.undo(d);
        lp.peers[0].commit(m).unwrap().unwrap();
    }
    let pk = lp.peers[1].engine.package(&over).unwrap().unwrap();
    lp.deliver(0, &pk).unwrap();
    let reads_c = |lp: &mut LocalPeer, i: usize| lp.peers[i].engine.get(&t, &k).unwrap() == Some(s("c"));
    assert!(reads_c(&mut lp, 0), "the replace hides the undeletes");
    let grew = |lp: &mut LocalPeer| {
        let n = lp.peers[0].engine.commit_ids().len();
        lp.peers[0].engine.snapshot(&t, &k).unwrap().unwrap();
        lp.peers[0].engine.commit_ids().len() - n
    };
    assert_eq!(grew(&mut lp), 3, "two sweeps (the cap, then the rest) and the snapshot");
    assert!(reads_c(&mut lp, 0));
    lp.sync_all().unwrap();
    assert!(reads_c(&mut lp, 1), "the sweeps decode as writer deltas");
    lp.advance(10);
    assert_eq!(grew(&mut lp), 1, "swept: the snapshot alone");
}

// spec/sync-compaction.md §1: a record merely lacking its creation is no hidden one: a snapshot before the
// creation arrives leaves it, and the entry reads with the edit in it once it does.
#[test]
fn partial_receipt_survives_compaction() {
    let k = ak("t:big.0");
    let mut lp = net(3, 0);
    let t = new_thing(&mut lp, 0);
    writer(&mut lp, t, 1);
    writer(&mut lp, t, 2);
    lp.sync_all().unwrap();
    let mut m = Mutation::new();
    m.op(t, &BIG, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(s("k"))], op: osis_crdt::Op::Set(s("first")) }).unwrap();
    let put = lp.peers[0].commit(m).unwrap().unwrap();
    sync(&mut lp, 0, 1);
    lp.advance(10);
    let mut m = Mutation::new();
    m.op(t, &BIG, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(s("k"))], op: osis_crdt::Op::Set(s("edited")) }).unwrap();
    let edit = lp.peers[1].commit(m).unwrap().unwrap();
    let pk = lp.peers[1].engine.package(&edit).unwrap().unwrap();
    lp.deliver(2, &pk).unwrap();
    assert_eq!(lp.peers[2].engine.get(&t, &k).unwrap(), Some(Value::Map(Default::default())));
    let before = lp.peers[2].engine.commit_ids().len();
    lp.peers[2].engine.snapshot(&t, &k).unwrap().unwrap();
    assert_eq!(lp.peers[2].engine.commit_ids().len(), before + 1, "the snapshot alone, no sweep");
    let pk = lp.peers[0].engine.package(&put).unwrap().unwrap();
    lp.deliver(2, &pk).unwrap();
    assert_eq!(lp.peers[2].engine.get(&t, &k).unwrap(), Some(Value::Map([(s("k"), s("edited"))].into_iter().collect())));
}


// spec/crdt.md §4.2, §5.6: a removed or reset text entry's records go with their writes, so a
// snapshot never carries the removed key (a removal, a map `replace`, `remove_aspect`).
#[test]
fn removed_text_entry_key_goes() {
    for reset in [None, Some(osis_crdt::Op::Replace(Value::Map(Default::default()))), Some(osis_crdt::Op::RemoveAspect)] {
        let k = ak("t:docs.0");
        let mut lp = net(1, 0);
        let t = new_thing(&mut lp, 0);
        let mut m = Mutation::new();
        m.op(t, &DOCS, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(s("SECRETKEY"))], op: osis_crdt::Op::Set(s("hello")) }).unwrap();
        lp.peers[0].commit(m).unwrap().unwrap();
        lp.advance(10);
        let mut m = Mutation::new();
        let op = reset.clone().unwrap_or_else(|| osis_crdt::Op::Remove(s("SECRETKEY")));
        m.op(t, &DOCS, osis_crdt::PathOp { path: vec![], op }).unwrap();
        lp.peers[0].commit(m).unwrap().unwrap();
        let c = lp.peers[0].engine.snapshot(&t, &k).unwrap().unwrap();
        let pk = lp.peers[0].engine.package(&c).unwrap().unwrap();
        assert!(!std::iter::once(&pk.bytes).chain(pk.blobs.iter().map(|(_, b)| b)).any(|b| b.windows(9).any(|x| x == b"SECRETKEY")), "{reset:?}");
    }
}

// spec/crdt.md §4.7, §5.7 Live: a snapshot written before T carries no write of the expiring delta,
// so a node holding only it, past T and with no way to get the expired commit, reads as a node that
// held the commit: others' writes in the element are held at both and show at neither.
#[test]
fn list_element_in_snapshot_before_expiry_reads_alike() {
    let k = ak("t:listtext.0");
    let (mut lp, t) = one_writer(3);
    let c = put_expiring(&mut lp, t, &LISTTEXT, &["abc"]);
    sync(&mut lp, 0, 1);
    lp.advance(10);
    let mut m = Mutation::new();
    m.op(t, &LISTTEXT, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Index(0)], op: osis_crdt::Op::Set(s("abcX")) }).unwrap();
    lp.peers[1].commit(m).unwrap().unwrap();
    lp.advance(10);
    let snap = lp.peers[1].engine.snapshot(&t, &k).unwrap().unwrap();
    let pks = packages_for(&mut lp, 1, 2);
    let held: Vec<_> = pks.iter().filter(|p| p.id != c && (p.id == snap || lp.peers[1].engine.header(&p.id).is_some_and(|h| !h.aspects.iter().any(|a| a.ak == k)))).collect();
    for pk in held {
        lp.deliver(2, pk).unwrap();
    }
    lp.advance(2 * 3_600_000);
    for i in [1, 2] {
        lp.peers[i].tick().unwrap();
    }
    let held = lp.peers[1].engine.get(&t, &k).unwrap();
    assert_eq!(held, Some(Value::List(Vec::new())), "the other writer's char goes with the element");
    assert_eq!(lp.peers[2].engine.get(&t, &k).unwrap(), held);
}


/// Peer 1 holding `n` commits of peer 2's on peer 2's thing, each `ts` ahead past `MAX_DRIFT`
/// (pending for drift); the examinations an unrelated arrival costs, those its `ts` coming
/// within reach costs, and the pending left.
fn drift_work(n: usize) -> (u64, u64, usize) {
    let mut lp = net(3, 0);
    let t = new_shared(&mut lp, 0);
    sync(&mut lp, 0, 1);
    let t2 = new_shared(&mut lp, 2);
    sync(&mut lp, 2, 1);
    lp.peers[2].clock.advance(3 * osis_base::format::MAX_DRIFT_MS);
    for i in 0..n {
        let mut m = Mutation::new();
        m.set(t2, &REG, &s(&format!("v{i}"))).unwrap();
        let c = lp.peers[2].commit(m).unwrap().unwrap();
        let pk = lp.peers[2].engine.package(&c).unwrap().unwrap();
        assert!(matches!(lp.deliver(1, &pk).unwrap(), Ingested::Pending(_, Reason::Drift)));
    }
    let e0 = lp.peers[1].engine.examined();
    let mut m = Mutation::new();
    m.set(t, &REG, &s("unrelated")).unwrap();
    let c = lp.peers[0].commit(m).unwrap().unwrap();
    let pk = lp.peers[0].engine.package(&c).unwrap().unwrap();
    assert!(matches!(lp.deliver(1, &pk).unwrap(), Ingested::Applied(_)));
    let e1 = lp.peers[1].engine.examined();
    // its timer: the first `ts` within reach
    let at = lp.peers[1].engine.next_timer().unwrap().expect("a wake for the drift");
    assert!(at <= lp.peers[2].engine.now().0, "{at}");
    lp.peers[1].clock.advance(3 * osis_base::format::MAX_DRIFT_MS);
    lp.peers[1].tick().unwrap();
    (e1 - e0, lp.peers[1].engine.examined() - e1, lp.peers[1].engine.pending().len())
}

// spec/commits.md §4 (Unjudgeable: examined again when what it awaits arrives), notes/test-scale.md
// Scale; notes/sync-facade.md (Pending: one parking place keyed by the missing thing): a commit
// pending for its `ts` is examined by no arrival but the clock reaching it, so n and 10n of them
// cost an unrelated arrival nothing, and each is examined once when its time comes.
#[test]
fn pending_commits_wake_only_for_what_they_await() {
    for n in [3, 30] {
        let (unrelated, due, left) = drift_work(n);
        assert_eq!(unrelated, 0, "an unrelated arrival examines none of {n}");
        assert_eq!(due as usize, n, "each of {n} examined once when its time comes");
        assert_eq!(left, 0, "all applied");
    }
}

// spec/commits.md §4 (its `ts` is more than `MAX_DRIFT` ahead: pending until the clock reaches
// it), spec/history.md §9 (`expires: T`: at T every value-carrying write dies): the engine's next
// timer is the earliest of every kind, a pending `ts` and an expiry either side of it.
#[test]
fn the_next_timer_is_the_earliest_of_every_kind() {
    let mut lp = net(3, 0);
    let mine = new_shared(&mut lp, 1);
    let t2 = new_shared(&mut lp, 2);
    sync(&mut lp, 2, 1);
    lp.peers[2].clock.advance(3 * osis_base::format::MAX_DRIFT_MS);
    let mut m = Mutation::new();
    m.set(t2, &REG, &s("ahead")).unwrap();
    let c = lp.peers[2].commit(m).unwrap().unwrap();
    let pk = lp.peers[2].engine.package(&c).unwrap().unwrap();
    assert!(matches!(lp.deliver(1, &pk).unwrap(), Ingested::Pending(_, Reason::Drift)));
    let drift = lp.peers[1].engine.next_timer().unwrap().expect("a wake for the drift");
    let now = lp.peers[1].engine.now().0;
    let mut expire = |at: u64| {
        let mut m = Mutation::new();
        m.set(mine, &REG, &s(&at.to_string())).unwrap();
        m.expires_all(Time(at));
        lp.peers[1].commit(m).unwrap().unwrap();
        lp.peers[1].engine.next_timer().unwrap()
    };
    assert_eq!(expire(drift + 1_000), Some(drift), "an expiry after the drift wake");
    assert!(now + 1_000 < drift);
    assert_eq!(expire(now + 1_000), Some(now + 1_000), "an expiry before it");
}

/// Peer 1 holding `n` commits of each of two strangers (peers 2 and 3, never met), pending for
/// their authors' records: the examinations learning peer 2's records costs, and how many still
/// await a record after (peer 2's then wait for its thing, which peer 1 does not read, to enter).
fn record_work(n: usize) -> (u64, usize) {
    let mut lp = net(4, 0);
    let mut recs = Vec::new();
    for k in [2, 3] {
        let t = new_thing(&mut lp, k);
        for i in 0..n {
            let mut m = Mutation::new();
            m.set(t, &REG, &s(&format!("v{i}"))).unwrap();
            let c = lp.peers[k].commit(m).unwrap().unwrap();
            let pk = lp.peers[k].engine.package(&c).unwrap().unwrap();
            // whole: no unit peer 1 syncs carries a stranger's writes
            let r = lp.deliver_any(1, &pk).unwrap();
            assert!(matches!(r, Ingested::Pending(_, Reason::MissingChain(_) | Reason::UnknownCreated(_))), "{r:?}");
        }
        let me = lp.peers[k].engine.tid();
        recs.push([me, lp.peers[k].engine.tid(), t].iter().filter_map(|x| lp.peers[k].engine.core.created(x).cloned()).collect::<Vec<_>>());
    }
    let e0 = lp.peers[1].engine.examined();
    lp.peers[1].engine.learn_records(recs.swap_remove(0)).unwrap();
    let pending = lp.peers[1].engine.pending();
    assert!(pending.iter().filter(|(_, r)| matches!(r, Reason::Outside(_))).count() <= n, "{pending:?}");
    (lp.peers[1].engine.examined() - e0, pending.iter().filter(|(_, r)| !matches!(r, Reason::Outside(_))).count())
}

// spec/commits.md §4 (Unjudgeable), notes/sync-facade.md (Pending): a record arriving examines
// only the commits parked under it, never those awaiting another.
#[test]
fn a_record_examines_only_what_awaits_it() {
    for n in [3, 30] {
        let (examined, left) = record_work(n);
        assert!(examined as usize >= n && examined as usize <= 2 * n, "{examined} examinations for {n} awaiting the record, {n} awaiting another");
        assert_eq!(left, n, "those of the other stranger still pend");
    }
}

/// Peer 0 writes one commit on its `x` and on peer 1's `y` (0 a writer there by a grant); peer 2
/// (a reader of `y`) holds all but `x`'s creation, the grant and the commit, then the commit: what it pends for
/// there, then whether 2 reads 0's write on `y` once the grant came. `x`'s tid drawn below `y`'s
/// or above it, so either part may be examined first.
fn record_and_reach(x_below: bool) -> (Reason, Tid, Option<Value>) {
    use osis_base::Role;
    use osis_schema::core_types::Grant;
    let mut lp = net(3, 0);
    let a = lp.peers[0].engine.tid();
    sync(&mut lp, 0, 1);
    let y = new_thing(&mut lp, 1);
    // 2 reads y
    let r = lp.peers[2].engine.tid();
    lp.peers[1].engine.grant(&y, &r, &Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None }).unwrap();
    sync(&mut lp, 1, 0);
    let grant = *lp.peers[1].engine.grant(&y, &a, &Grant { role: Role::Write, until: None, may_grant: false, retain: false, floor: None }).unwrap().commits.last().unwrap();
    let grant = package_for(&mut lp, 1, 2, grant);
    sync(&mut lp, 1, 0);
    // 2 reads x too: else no unit it syncs carries the commit's part on x
    let x = loop {
        let admin = lp.peers[0].engine.tid();
        let mut m = Mutation::new();
        let x = lp.peers[0].engine.new_thing(&mut m, admin);
        if (x < y) == x_below {
            m.set(x, &REG, &s("new")).unwrap();
            m.set(x, &osis_schema::core_types::RETENTION, &test_setting()).unwrap();
            lp.peers[0].commit(m).unwrap();
            lp.hold(x);
            break x;
        }
    };
    let xc = creation_of(&mut lp, 0, 2, x);
    // 2 is told of its grant on y (`tell_unless_held`)
    lp.tell_unless_held(2).unwrap();
    lp.hold_tells(true);
    lp.peers[0].engine.grant(&x, &r, &Grant { role: Role::Read, until: None, may_grant: false, retain: false, floor: None }).unwrap();
    let mut m = Mutation::new();
    m.set(y, &REG, &s("y")).unwrap();
    m.set(x, &REG, &s("x")).unwrap();
    let c = lp.peers[0].commit(m).unwrap().unwrap();
    let held_back = [grant.id, xc.id, c];
    // what 1 and 0 send 2, again while what it syncs grows; x's units among them, as 2
    // syncs once it holds x's record (held back here)
    let xs: osis_engine::local_peer::Synced = lp.peers[0].engine.unit_head(&x).unwrap().map(|_| (osis_engine::sync::Unit::thing(x), osis_engine::sync::Holding::Read)).into_iter().collect();
    let mut seen = xs.clone();
    let mut pks: Vec<_> = Vec::new();
    loop {
        let synced = lp.synced(2).unwrap();
        if !osis_engine::local_peer::join(&mut seen, &synced) && !pks.is_empty() {
            break;
        }
        pks = [1, 0].into_iter().flat_map(|i| lp.packages_under(i, &seen).unwrap()).collect();
        for p in pks.iter().filter(|p| !held_back.contains(&p.id)) {
            lp.deliver(2, p).unwrap();
        }
    }
    let cp = pks.iter().find(|p| p.id == c).unwrap();
    let Ingested::Pending(_, r) = lp.deliver(2, cp).unwrap() else { panic!("pends") };
    lp.hold_tells(false);
    lp.deliver(2, &grant).unwrap();
    (r, x, lp.peers[2].engine.get(&y, &ak("t:reg.0")).unwrap())
}

// spec/commits.md §4 (Unjudgeable; Examined again): a commit thrown out whole, one part awaiting
// its thing's record and another a reach, is examined again when the reach comes, whichever its
// first reason names: the reachable part applies, the other waits for its record.
#[test]
fn a_reach_wakes_a_commit_awaiting_a_record_too() {
    let mut firsts = std::collections::BTreeSet::new();
    for x_below in [false, true] {
        let (r, x, got) = record_and_reach(x_below);
        firsts.insert(matches!(r, Reason::UnknownCreated(t) if t == x));
        assert_eq!(got, Some(s("y")), "x below y {x_below}, first {r:?}: the grant lets y's part apply");
    }
    assert!(firsts.contains(&true), "a first reason naming x's record was reached: {firsts:?}");
}

// spec/commits.md §4 (Examined again: the clock reaching its expiry): a commit awaiting a record
// whose expiry passes is examined then, once; past it the clock wakes it no more, so no timer is
// due for good.
#[test]
fn an_expiry_passed_while_pending_sets_no_timer() {
    let mut lp = net(2, 0);
    // 1 reads t, its record away
    let t = new_shared(&mut lp, 0);
    let mut m = Mutation::new();
    m.set(t, &REG, &s("brief")).unwrap();
    let at = lp.peers[0].engine.now().0 + 3_600_000;
    m.expires(t, &REG, Time(at)).unwrap();
    let c = lp.peers[0].commit(m).unwrap().unwrap();
    let pk = packages_to(&mut lp, 0, 1).into_iter().find(|p| p.id == c).unwrap();
    // nor has its grant's fire come
    lp.hold_tells(true);
    assert!(matches!(lp.deliver(1, &pk).unwrap(), Ingested::Pending(..)));
    assert!(lp.peers[1].engine.next_timer().unwrap().is_some_and(|x| x <= at), "a wake at its expiry");
    lp.peers[1].clock.advance(2 * 3_600_000);
    lp.peers[1].tick().unwrap();
    let now = lp.peers[1].engine.now().0;
    assert!(lp.peers[1].engine.next_timer().unwrap().is_none_or(|x| x > now), "nothing due once it passed");
}

/// Peer 0 makes `n` things (each by its own commit; thing i's mint admin peer 0 or, mostly, an
/// earlier one, so a record chain may be away), then `m` commits, commit i writing two of them and
/// `u_i` (one of `m` things peer 1 syncs from the start: a part that applies, written by no other
/// commit), the clock moving between. Peer 1 is given those commits straight (`Engine::ingest`,
/// no fetch stand-in), each once, in `order`'s shuffle, restarted after the one at `restart`, no
/// wake lost after any: whether what it reads equals what peer 0 reads, and what still pends.
fn once_each(seed: u64, n: usize, m: usize) -> (Vec<Option<Value>>, Vec<Option<Value>>, usize) {
    let mut rng = crate::order::Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut lp = net_one(2); // 1 a node of 0's account
    let us: Vec<Tid> = (0..m).map(|_| new_thing(&mut lp, 0)).collect();
    sync(&mut lp, 0, 1);
    // things minted with the account or an earlier one as mint admin, each an actor so it may be one
    let me = crate::common::account_of(&mut lp);
    let mut things = us.clone();
    let had = lp.commit_ids(0);
    for _ in 0..n {
        lp.advance(10);
        let admin = match rng.below(3) {
            0 => me,
            _ if things.len() == m => me,
            _ => things[m + rng.below((things.len() - m) as u64) as usize],
        };
        let mut mu = Mutation::new();
        let t = lp.peers[0].engine.new_actor_in(&mut mu, admin);
        mu.set(t, &REG, &s("new")).unwrap();
        lp.peers[0].commit(mu).unwrap().unwrap();
        // node 1 holds it from its node root, so its commits are kept there whenever they come
        lp.hold_at(1, t);
        things.push(t);
    }
    for (i, u) in us.iter().enumerate() {
        lp.advance(10);
        let mut mu = Mutation::new();
        mu.set(*u, &REG, &s(&format!("u{i}"))).unwrap();
        for _ in 0..2 {
            let t = things[m + rng.below(n as u64) as usize];
            mu.set(t, &REG, &s(&format!("{i}"))).unwrap();
        }
        lp.peers[0].commit(mu).unwrap().unwrap();
    }
    // every commit made since, each actor's minting ahead of the commit writing it included
    let ids: Vec<CommitId> = lp.commit_ids(0).difference(&had).copied().collect();
    let mut order: Vec<_> = ids.iter().map(|c| lp.peers[0].engine.package(c).unwrap().unwrap()).collect();
    for i in (1..order.len()).rev() {
        order.swap(i, rng.below(i as u64 + 1) as usize);
    }
    let restart = rng.below(order.len() as u64) as usize;
    let read = |e: &mut osis_engine::Engine| things.iter().map(|t| e.get(t, &ak("t:reg.0")).unwrap()).collect::<Vec<_>>();
    for (i, pk) in order.iter().enumerate() {
        let e = &mut lp.peers[1].engine;
        e.ingest(&pk.bytes, pk.blobs.clone()).unwrap();
        // a full scan joins nothing the wakes left
        let before = read(e);
        assert_eq!(e.lost_wakes().unwrap(), Vec::new(), "seed {seed}: a wait ends only by its wake");
        assert_eq!(read(e), before, "seed {seed}: a part's wait ends only by its wake");
        if i == restart {
            lp.peers[1].restart(seed).unwrap();
        }
    }
    let want = read(&mut lp.peers[0].engine);
    let got = read(&mut lp.peers[1].engine);
    (want, got, lp.peers[1].engine.pending().len())
}

/// Peer `i`'s package carrying `t`'s creation record, as it sends peer `to`.
fn creation_of(lp: &mut LocalPeer, i: usize, to: usize, t: Tid) -> osis_engine::local_peer::Package {
    packages_for(lp, i, to).into_iter().find(|p| osis_commit::CommitBlob::decode(&p.bytes).unwrap().header.aspects.iter().any(|a| a.tid == t && a.ak.as_str() == "created.0")).unwrap()
}

/// Peer `i`'s commit minting `t`, whole, as `t`'s thing unit carries it.
fn minting_of(lp: &mut LocalPeer, i: usize, t: Tid) -> osis_engine::local_peer::Package {
    let e = &mut lp.peers[i].engine;
    let c = e.commit_ids().into_iter().find(|c| e.header(c).is_some_and(|h| h.aspects.iter().any(|a| a.tid == t && a.ak.as_str() == "created.0"))).unwrap();
    e.package(&c).unwrap().unwrap()
}

/// Peer 1, a node of peer 0's account, holds U; peer 0 makes X and commits C writing U and X:
/// U, X, C, C's package (whole: U's and X's thing units carry it) and X's minting, none given
/// to peer 1, which holds the commits giving X its keysets, waiting for X's record. Built once
/// (`LocalPeer::cached`).
fn record_away() -> (LocalPeer, (Tid, Tid, osis_base::CommitId, osis_engine::local_peer::Package, osis_engine::local_peer::Package)) {
    LocalPeer::cached("waits::record_away", || {
        let mut lp = net_one(2);
        let u = new_shared(&mut lp, 0);
        sync(&mut lp, 0, 1);
        let x = new_shared(&mut lp, 0);
        let xc = minting_of(&mut lp, 0, x);
        for pk in packages_for(&mut lp, 0, 1) {
            if lp.peers[0].engine.writes_keyset(&x, &pk.id) {
                assert!(matches!(lp.peers[1].engine.ingest(&pk.bytes, Vec::new()).unwrap(), Ingested::Pending(..)), "X's steps wait for its record");
            }
        }
        let mut m = Mutation::new();
        m.set(u, &REG, &s("u")).unwrap();
        m.set(x, &REG, &s("x")).unwrap();
        let c = lp.peers[0].commit(m).unwrap().unwrap();
        let cp = lp.peers[0].engine.package(&c).unwrap().unwrap();
        (lp, (u, x, c, cp, xc))
    })
}

// spec/commits.md §4 (Unjudgeable; Pending storage), spec/overview.md Determinism: a part
// of an applied commit on a thing whose record is away waits in the commit's pending copy (its
// carrier kept) and joins when the record comes, the commit not given again; the facade names it
// then (`unpended_feed`), so sync takes its carriers off their peers' budgets.
#[test]
fn an_applied_commits_part_joins_when_its_record_comes() {
    let (mut lp, (u, x, c, cp, xc)) = record_away();
    let e = &mut lp.peers[1].engine;
    assert_eq!(e.ingest(&cp.bytes, Vec::new()).unwrap(), Ingested::Applied(c));
    assert_eq!(e.get(&u, &ak("t:reg.0")).unwrap(), Some(s("u")), "the part held applies");
    assert!(e.pends(&c), "the part away is kept with its commit: its carrier stays");
    let mut unpended = e.unpended_feed();
    e.ingest(&xc.bytes, Vec::new()).unwrap();
    assert_eq!(e.get(&x, &ak("t:reg.0")).unwrap(), Some(s("x")), "joins once the record comes");
    assert!(e.pending().is_empty(), "{:?}", e.pending());
    // and xc: its parts on x waited for x to enter, which it brings in (spec/commits.md §4
    // Outside the node closure)
    let told: std::collections::BTreeSet<_> = unpended.added().into_iter().collect();
    assert_eq!(told, [c, xc.id].into_iter().collect(), "sync is told: their carriers give something held now");
}

// spec/commits.md §4 (Unjudgeable; Examined again): an applied commit with parts on two things
// whose records are away: each part joins when its own record comes, whichever comes first.
#[test]
fn each_waiting_part_joins_at_its_own_record() {
    for first in [0, 1] {
        let mut lp = net_one(2); // 1 a node of 0's account
        let u = new_thing(&mut lp, 0);
        sync(&mut lp, 0, 1);
        let mut made = Vec::new();
        for _ in 0..2 {
            let t = new_thing(&mut lp, 0);
            let pk = minting_of(&mut lp, 0, t);
            made.push((t, pk));
        }
        let mut m = Mutation::new();
        m.set(u, &REG, &s("u")).unwrap();
        for (t, _) in &made {
            m.set(*t, &REG, &s("c")).unwrap();
        }
        let c = lp.peers[0].commit(m).unwrap().unwrap();
        let cp = lp.peers[0].engine.package(&c).unwrap().unwrap();
        let e = &mut lp.peers[1].engine;
        assert_eq!(e.ingest(&cp.bytes, Vec::new()).unwrap(), Ingested::Applied(c));
        let (t, pk) = &made[first];
        e.ingest(&pk.bytes, Vec::new()).unwrap();
        assert_eq!(e.get(t, &ak("t:reg.0")).unwrap(), Some(s("c")), "{first}: its part joins, the other still away");
        assert_eq!(e.lost_wakes().unwrap(), Vec::new());
    }
}

// spec/commits.md §4 (Unjudgeable; Examined again), notes/sync-facade.md Blob waits: a
// commit with a paged part whose pages are away and a part whose thing's record is away: the
// record coming joins its part without decoding the paged part again (its walk still lacks
// pages: none of its held pages read), and the pages coming join theirs. Fails with the paged
// part decoded at each examination.
#[test]
fn a_record_joins_its_part_beside_a_part_waiting_for_pages() {
    let map: osis_base::ValueMap = (0..2000).map(|i| (Value::Str(format!("key {i:05}")), Value::Str("v".repeat(60)))).collect();
    let mut lp = net_one(2); // 1 a node of 0's account
    let u = new_thing(&mut lp, 0);
    sync(&mut lp, 0, 1);
    let t = new_thing(&mut lp, 0);
    let tc = minting_of(&mut lp, 0, t);
    let mut m = Mutation::new();
    m.set(u, &BIG, &Value::Map(map.clone())).unwrap();
    m.set(t, &REG, &s("t")).unwrap();
    let c = lp.peers[0].commit(m).unwrap().unwrap();
    let cp = lp.peers[0].engine.package(&c).unwrap().unwrap();
    assert!(!cp.blobs.is_empty(), "paged");
    let e = &mut lp.peers[1].engine;
    e.ingest(&cp.bytes, Vec::new()).unwrap();
    assert!(e.pending().iter().any(|x| x.0 == c), "its parts wait");
    // half the pages its walk asks for: some held, more wanted
    let held: std::collections::BTreeMap<_, _> = cp.blobs.iter().cloned().collect();
    let mut give: Vec<_> = e.blob_wants().unwrap().missing.iter().filter_map(|b| held.get(b).map(|x| (*b, x.clone()))).collect();
    give.truncate(give.len() / 2);
    assert!(!give.is_empty());
    e.put_blobs(give).unwrap();
    assert!(e.blob_wants().unwrap().missing.iter().any(|b| held.contains_key(b)), "more pages wanted");
    osis_base::costs::take();
    e.ingest(&tc.bytes, Vec::new()).unwrap();
    let costs = osis_base::costs::take();
    let read = costs.iter().find(|x| x.0 == "pages read").map_or(0, |x| x.2);
    assert_eq!(e.get(&t, &ak("t:reg.0")).unwrap(), Some(s("t")), "the record's part joins");
    assert_eq!(e.get_typed(&u, &BIG).unwrap(), None, "the paged part still waits");
    assert_eq!(read, 0, "the paged part not decoded again");
    assert_eq!(e.lost_wakes().unwrap(), Vec::new());
    e.put_blobs(cp.blobs.clone()).unwrap();
    assert_eq!(e.get_typed(&u, &BIG).unwrap(), Some(Value::Map(map)));
    assert!(e.pending().is_empty(), "{:?}", e.pending());
}

// spec/commits.md §4 (Pending storage): the waiting part is kept only while a carrier is; with
// its last carrier gone it counts as never received, and a copy brings it again.
#[test]
fn an_applied_commits_waiting_part_goes_with_its_carrier() {
    let (mut lp, (_, x, c, cp, xc)) = record_away();
    let e = &mut lp.peers[1].engine;
    e.ingest(&cp.bytes, Vec::new()).unwrap();
    assert!(e.release_entry(&c).unwrap());
    e.ingest(&xc.bytes, Vec::new()).unwrap();
    assert_eq!(e.get(&x, &ak("t:reg.0")).unwrap(), Some(s("new")), "never received");
    e.ingest(&cp.bytes, Vec::new()).unwrap();
    assert_eq!(e.get(&x, &ak("t:reg.0")).unwrap(), Some(s("x")), "a copy brings it");
    assert!(e.pending().is_empty(), "{:?}", e.pending());
}

// spec/commits.md §4 (Unjudgeable; Order independence), spec/overview.md Determinism: every
// commit given once, in any order, with a restart anywhere: a waiting part is examined when what
// it awaits arrives (`lost_wakes`), and once all are held nothing pends and the node reads what
// the writer reads (record chains away included). The quick size (a property): seeds 0..24.
#[test]
#[ignore = "property"]
fn every_part_given_once_joins_in_any_order_plain() {
    let name = "waits::every_part_given_once_joins_in_any_order_plain";
    let replay = |_: u64| format!("cargo test -p osis-engine --test it -- --ignored --exact {name}");
    osis_base::testenv::run_seeds(name, &(0..24).collect::<Vec<u64>>(), false, replay, |seed| {
        let (want, got, left) = once_each(seed, 4, 3);
        assert_eq!(got, want, "seed {seed}");
        assert_eq!(left, 0, "seed {seed}: nothing pends");
    });
}

// spec/commits.md §4 (Unjudgeable: every arrival that applies examines again what waits for
// it; a node applies in one storage transaction): one failed write (the device stays up) at any
// write of the arrival letting a pending commit be judged leaves that commit to be judged, as an
// open of the store judges every pending commit: at the next tick, or when a copy comes again
#[test]
fn a_failed_write_in_a_waking_arrival_leaves_the_wait_due() {
    for again in [true, false] {
        for n in 0.. {
            let mut lp = net(3, 0);
            let t = new_thing(&mut lp, 0);
            let (w, r) = (lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
            set_grant(&mut lp.peers[0].engine, t, r, Some(grant(osis_base::Role::Read)), None);
            sync(&mut lp, 0, 2);
            let g = set_grant(&mut lp.peers[0].engine, t, w, Some(grant(osis_base::Role::Write)), None);
            sync(&mut lp, 0, 1);
            let mut m = Mutation::new();
            m.set(t, &REG, &s("written")).unwrap();
            let c = lp.peers[1].commit(m).unwrap().unwrap();
            let cp = lp.peers[1].engine.package(&c).unwrap().unwrap();
            let gp = lp.peers[0].engine.package(&g).unwrap().unwrap();
            // the writer's grant not held: its write waits
            let got = lp.peers[2].engine.ingest(&cp.bytes, cp.blobs.clone()).unwrap();
            assert_eq!(got, Ingested::Pending(c, Reason::MissingChain(w)));
            let p = &mut lp.peers[2];
            p.backend.faults().at(n, osis_store::Fault::Fail);
            let res = p.engine.ingest(&gp.bytes, gp.blobs.clone());
            if p.backend.faults().writes() <= n {
                assert_eq!(res.unwrap(), Ingested::Applied(g));
                assert!(n >= 2, "the grant and the write's wake are two transactions: {n}");
                break;
            }
            p.backend.faults().revive();
            let e = &mut p.engine;
            // the grant again, as a peer gives what failed (a duplicate where it landed)
            e.ingest(&gp.bytes, gp.blobs.clone()).unwrap();
            if again {
                e.ingest(&cp.bytes, cp.blobs.clone()).unwrap();
            } else {
                e.tick().unwrap();
            }
            assert!(e.pending().is_empty(), "write {n} (copy again: {again}): {:?}", e.pending());
            assert_eq!(e.get(&t, &ak("t:reg.0")).unwrap(), Some(s("written")), "write {n}");
        }
    }
}
