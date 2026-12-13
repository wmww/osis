//! What carries a pending commit (spec/commits.md §4 Pending storage): a commit pends, and a thing
//! it awaits is held for itself (spec/history.md §12 What a held thing needs), only while an entry
//! or a report carries it. Reports: rotation::tests_stranded.

use crate::common::{ak, upkeep, REG};
use osis_base::{CommitId, Tid, Value};
use osis_crdt::{Op, PathOp};
use osis_engine::local_peer::LocalPeer;
use osis_engine::{Carrier, Engine, Mutation};
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

/// Peer 0 makes X and grants peer 1 read; peer 1 holds X. (lp, X)
fn base() -> (LocalPeer, Tid) {
    let (mut lp, ps) = crate::flows::accounts(2);
    let e0 = &mut lp.peers[0].engine;
    let mut m = Mutation::new();
    let x = e0.new_actor_in(&mut m, ps[0]);
    e0.commit(m).unwrap();
    e0.grant(&x, &ps[1], &crate::flows::grant_of(osis_base::Role::Read)).unwrap();
    crate::common::told(&mut lp, 0, 1, x);
    let d1 = lp.peers[1].engine.tid();
    let mut m = Mutation::new();
    m.op(d1, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(x)) }).unwrap();
    lp.peers[1].engine.commit(m).unwrap();
    let all = lp.peers[0].engine.commit_ids();
    crate::flows::send_carried(&mut lp, 0, 1, &all);
    crate::flows::send_carried(&mut lp, 0, 1, &all);
    upkeep(&mut lp.peers[1].engine);
    assert!(lp.peers[1].engine.closure_holds(&x));
    (lp, x)
}

/// Peer 0 mints W with admin X and X's strong to it (C) and writes W's `REG` again (D): (W, C,
/// D's bytes, D).
fn minted(lp: &mut LocalPeer, x: Tid, v: &str) -> (Tid, CommitId, Vec<u8>, CommitId) {
    minted_with(lp, x, &[(&REG, v)])
}

/// `minted`, D writing `writes` on W.
fn minted_with(lp: &mut LocalPeer, x: Tid, writes: &[(&osis_schema::Aspect<Value>, &str)]) -> (Tid, CommitId, Vec<u8>, CommitId) {
    let e0 = &mut lp.peers[0].engine;
    let (w, c) = crate::common::mint_from(e0, x, x, &[]);
    let mut m = Mutation::new();
    for (a, v) in writes {
        m.set(w, *a, &crate::common::s(v)).unwrap();
    }
    let d = e0.commit(m).unwrap().unwrap();
    (w, c, e0.package(&d).unwrap().unwrap().bytes, d)
}

/// Peer 0 sends peer 1 C as a sync carries it, again once peer 1 holds C's strong to W: W is
/// wanted then, found at peer 0, and its minting goes under its unit.
fn brings(lp: &mut LocalPeer, c: CommitId) {
    crate::flows::send_carried(lp, 0, 1, &[c]);
    crate::flows::send_carried(lp, 0, 1, &[c]);
}

/// Whether something pending at `e` awaits `w`'s record (W held for itself, `Root::Awaited`).
fn awaited(e: &Engine, w: &Tid) -> bool {
    e.core.ix.awaits.contains_key(&osis_engine::apply::Await::Record(*w))
}

/// Peer 1's carriers of `c` (`apply::carriers`: its rows, as an open loads them).
fn carrier_rows(lp: &mut LocalPeer, c: &CommitId) -> usize {
    lp.peers[1].engine.pending_carriers(c).len()
}

// spec/commits.md §4 Pending storage (taken from no carrier, never received at the end of its
// transaction), spec/history.md §12 What a held thing needs: D on W, whose record peer 1 lacks, taken with no
// carrier (`ingest_valid(_, None)`) neither pends nor roots W, across pass ends and a restart.
#[test]
fn a_commit_taken_from_no_carrier_is_not_kept() {
    let (mut lp, x) = base();
    let (w, _, d_bytes, d) = minted(&mut lp, x, "d");
    let e1 = &mut lp.peers[1].engine;
    e1.ingest_valid(&d_bytes, None).unwrap();
    assert!(!e1.pends(&d) && e1.header(&d).is_none(), "nothing of D kept");
    assert!(!awaited(e1, &w));
    upkeep(e1);
    lp.peers[1].restart(0).unwrap();
    upkeep(&mut lp.peers[1].engine);
    let e1 = &mut lp.peers[1].engine;
    assert!(!e1.pends(&d) && e1.core.created(&w).is_none(), "{}", e1.why_kept(&w));
    assert_eq!(carrier_rows(&mut lp, &d), 0);
}

// spec/commits.md §4 Pending storage (a carrier is a fact as long as it holds, pending or applied):
// an entry carries a commit from its take until sync lets the entry go, through the commit's
// apply, so a part of it that comes to wait again is carried while the entry stays (failed with
// carrier rows kept only while a commit pends: `order::a_bad_part_is_bad_while_its_epoch_waits`
// is that case).
#[test]
fn an_entry_carries_an_applied_commit_until_it_is_let_go() {
    let (mut lp, x) = base();
    let (_, c, _, d) = minted(&mut lp, x, "d");
    brings(&mut lp, c);
    let b = lp.peers[0].engine.package(&d).unwrap().unwrap().bytes;
    lp.peers[1].receive(&b, Vec::new()).unwrap();
    let e1 = &mut lp.peers[1].engine;
    assert!(e1.header(&d).is_some() && !e1.pends(&d), "D applied");
    assert!(e1.entry_carried(&d), "its entry carries it, applied");
    e1.release_entry(&d).unwrap();
    assert!(!e1.entry_carried(&d), "let go");
    assert!(e1.header(&d).is_some(), "an applied commit stays");
}

// spec/commits.md §4 Pending storage (with none left it counts as never received, until a carrier
// brings it again): D, carried by an entry alone, goes with what it rooted once its entry goes. An
// entry brings it again: it pends as before, and goes with that entry.
#[test]
fn a_commit_let_go_and_brought_again_pends_by_its_carriers() {
    let (mut lp, x) = base();
    let (w, _, b, d) = minted(&mut lp, x, "d");
    lp.peers[1].receive(&b, Vec::new()).unwrap();
    let e1 = &mut lp.peers[1].engine;
    assert!(e1.release_entry(&d).unwrap(), "D had its entry alone");
    upkeep(e1);
    assert!(!e1.pends(&d) && !awaited(e1, &w) && e1.pending_carriers(&d).is_empty());
    lp.peers[1].receive(&b, Vec::new()).unwrap();
    upkeep(&mut lp.peers[1].engine);
    let e1 = &mut lp.peers[1].engine;
    assert_eq!(e1.pending_carriers(&d), vec![Carrier::Entry]);
    assert!(e1.pends(&d) && awaited(e1, &w), "brought again, it roots its thing");
    assert!(e1.release_entry(&d).unwrap());
    upkeep(e1);
    assert!(!awaited(e1, &w));
    assert_eq!(carrier_rows(&mut lp, &d), 0);
}

// spec/commits.md §4 Pending storage, spec/validity.md §1.7 Received: D, carried by an entry,
// pends for W's record a while; once C brings it D applies, received when it first came: a
// frontier as of a time between its arrival and its apply lists it, one before its arrival does not.
#[test]
fn a_commit_that_waited_for_its_record_was_received_when_it_came() {
    let (mut lp, x) = base();
    let (w, c, b, d) = minted(&mut lp, x, "d");
    let before = lp.peers[1].engine.wall();
    lp.advance(1_000);
    lp.peers[1].receive(&b, Vec::new()).unwrap();
    assert!(lp.peers[1].engine.pends(&d));
    lp.advance(10_000);
    let between = lp.peers[1].engine.wall();
    lp.advance(10_000);
    brings(&mut lp, c);
    upkeep(&mut lp.peers[1].engine);
    let author = lp.peers[0].engine.tid();
    let e1 = &mut lp.peers[1].engine;
    assert!(!e1.pends(&d) && e1.header(&d).is_some(), "D applied");
    let scope = osis_engine::LoweringScope { roles: std::collections::BTreeMap::from([(author, BTreeSet::from([w]))]), content: std::collections::BTreeMap::from([(author, BTreeSet::from([w]))]) };
    assert!(e1.frontier(&scope, between).unwrap().commits.contains(&d), "received when it came");
    assert!(!e1.frontier(&scope, before).unwrap().commits.contains(&d));
}

/// `bytes` (a commit) with its parts `keep` picks, the rest left out.
fn parts_of(bytes: &[u8], keep: impl Fn(usize) -> bool) -> Vec<u8> {
    let mut b = osis_commit::CommitBlob::decode(bytes).unwrap();
    b.parts.retain(|p| keep(p.ai));
    b.encode()
}

/// The work of `f` by counter: examinations, signature checks, store rows written and read.
fn work(f: impl FnOnce()) -> [u64; 4] {
    osis_base::costs::take();
    f();
    let c = osis_base::costs::take();
    let n = |k: &str| c.iter().filter(|x| x.0 == k).map(|x| x.2).sum::<u64>();
    [n("examine"), n("examine: signature"), n("store rows written"), n("store rows read")]
}

// spec/commits.md §4 Pending storage, spec/validity.md §1.7 Received: D (two parts) pends for
// W's record, first carried by an entry with one part. Handed again as it is, each arrival costs a
// lookup, the same at 1 and 10 arrivals: no examination, no signature check, no row written. A
// copy forging that part (same ID, other bytes) is judged, the stored copy kept; one bringing the
// other part is judged and takes it, after which the whole copy handed again costs a lookup too.
// Once C comes, D applies with both parts, received when it first came.
#[test]
fn a_pending_commit_handed_again_costs_a_lookup_unless_it_brings_something() {
    let (mut lp, x) = base();
    let (w, c, b, d) = minted_with(&mut lp, x, &[(&REG, "d"), (&crate::common::GONE, "g")]);
    let first = osis_commit::CommitBlob::decode(&b).unwrap().parts[0].ai;
    let half = parts_of(&b, |ai| ai == first);
    let before = lp.peers[1].engine.wall();
    lp.advance(1_000);
    assert!(lp.peers[1].engine.ingest_valid(&half, Some(Carrier::Entry)).unwrap().is_some());
    assert!(lp.peers[1].engine.pends(&d));
    lp.advance(10_000);
    let between = lp.peers[1].engine.wall();
    lp.advance(10_000);
    let again = |lp: &mut LocalPeer, bytes: &[u8], n: usize| {
        work(|| {
            for _ in 0..n {
                let out = lp.peers[1].engine.ingest_valid(bytes, Some(Carrier::Entry)).unwrap();
                assert!(matches!(out, Some(osis_engine::Ingested::Pending(..))), "{out:?}");
            }
        })
    };
    let (one, ten) = (again(&mut lp, &half, 1), again(&mut lp, &half, 10));
    assert_eq!(one[..3], [0, 0, 0], "a copy bringing nothing is not examined, checked or written: {one:?}");
    assert_eq!(ten.map(|x| x / 10), one, "per arrival, flat: {one:?} {ten:?}");
    assert_eq!(ten.map(|x| x % 10), [0; 4]);

    // a forged part: same ID, other bytes
    let mut forged = osis_commit::CommitBlob::decode(&half).unwrap();
    let last = forged.parts[0].delta.len() - 1;
    forged.parts[0].delta[last] ^= 1;
    let forged = forged.encode();
    let judged = work(|| {
        let _ = lp.peers[1].engine.ingest_valid(&forged, Some(Carrier::Entry));
    });
    assert!(judged[0] > 0, "a forged copy is judged: {judged:?}");
    assert!(lp.peers[1].engine.pends(&d));

    // the other part, by an entry
    let judged = work(|| {
        lp.peers[1].receive(&b, Vec::new()).unwrap();
    });
    assert!(judged[0] > 0, "a copy bringing a part is judged: {judged:?}");
    assert_eq!(lp.peers[1].engine.pending_carriers(&d), vec![Carrier::Entry]);
    let whole = |lp: &mut LocalPeer, n: usize| {
        work(|| {
            for _ in 0..n {
                lp.peers[1].receive(&b, Vec::new()).unwrap();
            }
        })
    };
    let (one, ten) = (whole(&mut lp, 1), whole(&mut lp, 10));
    assert_eq!(one[..3], [0, 0, 0], "{one:?}");
    assert_eq!(ten.map(|x| x / 10), one, "{one:?} {ten:?}");

    assert!(lp.peers[1].engine.pends(&d), "kept by its entry");
    brings(&mut lp, c);
    upkeep(&mut lp.peers[1].engine);
    let author = lp.peers[0].engine.tid();
    let e1 = &mut lp.peers[1].engine;
    assert!(!e1.pends(&d) && e1.header(&d).is_some(), "D applied");
    assert_eq!(e1.get(&w, &ak("t:reg.0")).unwrap(), Some(Value::Str("d".into())), "the stored part, not the forged one");
    assert_eq!(e1.get(&w, &ak("t:gone.0")).unwrap(), Some(Value::Str("g".into())), "the part a later copy brought");
    let scope = osis_engine::LoweringScope { roles: std::collections::BTreeMap::from([(author, BTreeSet::from([w]))]), content: std::collections::BTreeMap::from([(author, BTreeSet::from([w]))]) };
    assert!(e1.frontier(&scope, between).unwrap().commits.contains(&d), "received when it first came");
    assert!(!e1.frontier(&scope, before).unwrap().commits.contains(&d));
}

// spec/crdt.md §2.2, spec/commits.md §4: D, written more than MAX_DRIFT ahead of peer 1's clock,
// pends for drift; once peer 1's clock reaches it, D handed again before any tick applies, as an
// examination would apply it: a copy bringing nothing is a lookup only while nothing of its wait
// is due.
#[test]
fn a_pending_commit_handed_again_once_its_drift_passed_applies() {
    let (mut lp, x) = base();
    let ahead = 3 * osis_base::format::MAX_DRIFT_MS;
    lp.peers[0].clock.advance(ahead);
    let mut m = Mutation::new();
    m.set(x, &REG, &Value::Str("ahead".into())).unwrap();
    let d = lp.peers[0].engine.commit(m).unwrap().unwrap();
    let pk = lp.peers[0].engine.package(&d).unwrap().unwrap();
    let e1 = &mut lp.peers[1].engine;
    assert!(matches!(e1.ingest(&pk.bytes, pk.blobs.clone()).unwrap(), osis_engine::Ingested::Pending(_, osis_engine::Reason::Drift)));
    lp.peers[1].clock.advance(ahead);
    let e1 = &mut lp.peers[1].engine;
    assert_eq!(e1.ingest(&pk.bytes, Vec::new()).unwrap(), osis_engine::Ingested::Applied(d), "examined, not a lookup");
    assert_eq!(e1.get(&x, &ak("t:reg.0")).unwrap(), Some(Value::Str("ahead".into())));
}

// spec/sync-judgement.md §1 (Unjudged blobs), spec/history.md §12 (Judged at the end of the
// pass): D pending whole waits as its entries' grace for the passes in flight as it came to pend,
// and no other: a pass begun after holds it no longer.
#[test]
fn a_pending_commits_wait_is_the_passes_in_flight_as_it_came() {
    let (mut lp, x) = base();
    let (_, _, b, d) = minted(&mut lp, x, "d");
    let e1 = &mut lp.peers[1].engine;
    let p = e1.begin_pass();
    e1.passes_in_flight(&[p].into()).unwrap();
    lp.peers[1].receive(&b, Vec::new()).unwrap();
    let e1 = &mut lp.peers[1].engine;
    assert!(e1.pends_unjudged(&d));
    let q = e1.begin_pass();
    e1.passes_in_flight(&[p, q].into()).unwrap();
    assert!(!e1.pend_passes_ended(&d), "the pass it came in, in flight");
    e1.passes_in_flight(&[q].into()).unwrap();
    assert!(e1.pend_passes_ended(&d), "a pass begun after it came holds it no longer");
}
