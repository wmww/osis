//! Stranded reports at the receiver (spec/permissions.md §4 Stranded, §3 Re-seal): the holder
//! keys a report brings are taken along the holder's authority chain alone, and the re-seal it
//! asks for writes only what differs.

#![allow(clippy::unwrap_used)]
use super::tests::{grant, granted, independent_thing, synced};
use super::Reseal;
use crate::local_peer::LocalPeer;
use osis_base::{CommitId, Role, Tid};
use std::collections::BTreeSet;

/// Peer 2's holder T holds read on G, an independent thing of peer 0's; everyone synced. (lp, G, T)
fn holder_on_g() -> (LocalPeer, Tid, Tid) {
    let (lp, (g, t)) = LocalPeer::cached("rotation::tests_stranded::holder_on_g", || {
        let mut lp = synced(3);
        let t = independent_thing(&mut lp, 2);
        lp.sync_all().unwrap();
        let g = independent_thing(&mut lp, 0);
        lp.peers[0].engine.grant(&g, &t, &grant(Role::Read)).unwrap();
        lp.sync_all().unwrap();
        (lp, (g, t))
    });
    (lp, g, t)
}

fn held(lp: &LocalPeer, i: usize, ids: &[CommitId]) -> usize {
    ids.iter().filter(|c| lp.peers[i].engine.header(c).is_some()).count()
}

fn ids_of(keys: &osis_blob::Certificates) -> Vec<CommitId> {
    keys.commits.iter().map(|v| osis_commit::CommitBlob::decode(&osis_base::encode(v)).unwrap().id()).collect()
}

// spec/permissions.md §4 (stranded), spec/crypto.md §4 (Reported): the receiver takes the holder
// keys as evidence; a node gone from the holder learns its keyset only so. T rotates
// unseen by peer 0; the holder keys of T from peer 2 bring T's new keyset to peer 0.
#[test]
fn holder_keys_bring_the_holders_new_keyset_spec_permissions_4() {
    let (mut lp, _, t) = holder_on_g();
    let k = lp.peers[2].engine.rotate_leaving_out(&t, &[Role::Read], &[]).unwrap().unwrap();
    assert!(lp.peers[0].engine.header(&k).is_none(), "peer 0 lacks T's new keyset");
    let keys = lp.peers[2].engine.holder_keys(&t).unwrap();
    assert!(ids_of(&keys).contains(&k));
    assert!(lp.peers[0].engine.take_holder_keys(&t, &keys, None).unwrap() > 0);
    assert!(lp.peers[0].engine.current_keys(&t).unwrap().contains(&k), "T's new keyset taken");
}

// spec/permissions.md §4 (stranded), spec/wire.md §9 Holder keys: a receiver that knows nothing
// of the holder takes its keys (a stranger granting from outside): the chain grows as each record
// is learned, and the steps placing the keys a chain commit lists (its signer's) come with it.
// Peer 1, apart from peer 0, takes the keys of a thing peer 0's node minted.
#[test]
fn holder_keys_reach_a_receiver_knowing_nothing_of_the_chain_spec_permissions_4() {
    let mut lp = crate::local_peer::LocalPeer::new_apart(2, 0, super::tests::T0).unwrap();
    let me = lp.peers[0].engine.tid();
    let mut m = crate::Mutation::new();
    let t = lp.peers[0].engine.new_thing(&mut m, me);
    lp.peers[0].commit(m).unwrap();
    lp.peers[0].engine.make_independent(&t).unwrap();
    let keys = lp.peers[0].engine.holder_keys(&t).unwrap();
    assert!(!lp.peers[1].engine.knows(&me), "peer 1 knows nothing of the chain");
    lp.peers[1].engine.take_holder_keys(&t, &keys, None).unwrap();
    assert_eq!(lp.peers[1].engine.current_keys(&t).unwrap(), lp.peers[0].engine.current_keys(&t).unwrap(), "T's keys taken");
}

// spec/permissions.md §4 (stranded): nothing off the holder's authority chain is taken (peer
// input never causes unbounded storage, spec/sync-hostile.md §1). A report naming T that
// carries the role commits and record of X (and the step of X's mint admin, on T's chain too), an independent thing of peer 2's peer 0 never saw, leaves peer 0
// none of them; X's keys named under X itself are taken only as a holder's (X holds nothing).
#[test]
fn holder_keys_take_nothing_off_the_chain_spec_permissions_4() {
    let (mut lp, _, t) = holder_on_g();
    let x = independent_thing(&mut lp, 2);
    let keys = lp.peers[2].engine.holder_keys(&x).unwrap();
    let on_x = |c: &CommitId| lp.peers[2].engine.header(c).is_some_and(|h| h.aspects.iter().any(|a| a.tid == x));
    let mut ids = ids_of(&keys);
    ids.retain(|c| lp.peers[0].engine.header(c).is_none() && on_x(c));
    assert!(!ids.is_empty() && !lp.peers[0].engine.knows(&x));
    lp.peers[0].engine.take_holder_keys(&t, &keys, None).unwrap();
    assert_eq!(held(&lp, 0, &ids), 0, "X's commits not kept");
    assert!(!lp.peers[0].engine.knows(&x), "X's record not kept");
}

// spec/permissions.md §3 (Re-seal), §4 (stranded): a re-seal a Stranded message asks for writes
// the holder's boxes at every current epoch held, unless each is as Seal gives it: the asked re-seal writes only where a box is missing or
// differs from the one Seal gives now, so asking again changes nothing once met.
#[test]
fn an_asked_reseal_writes_only_what_differs_spec_permissions_3() {
    let (mut lp, g, tids) = granted(2, &[(1, Role::Read)]);
    let m = tids[1];
    let ask = |lp: &mut LocalPeer| lp.peers[0].engine.run(|tx| super::reseal_one(tx, g, m, &BTreeSet::from([Role::Read]), Reseal::Asked)).unwrap().commits.len();
    assert_eq!(ask(&mut lp), 0, "boxed as Seal gives: nothing");
    lp.peers[0].engine.rotate_leaving_out(&g, &[Role::Read], &[m]).unwrap().unwrap();
    assert_eq!(ask(&mut lp), 1, "left out: re-sealed");
    assert_eq!(ask(&mut lp), 0, "met: nothing more");
}

// spec/permissions.md §4 (stranded): no grant write of anything off the chain. Peer 0 knows X, a
// independent thing of peer 2's on no path to T; a report naming T that carries a later grant on X leaves
// peer 0 without it.
#[test]
fn holder_keys_take_no_grant_write_off_the_chain_spec_permissions_4() {
    let (mut lp, _, t) = holder_on_g();
    let x = independent_thing(&mut lp, 2);
    lp.sync_all().unwrap();
    let p1 = lp.peers[1].engine.tid();
    let c = lp.peers[2].engine.grant(&x, &p1, &grant(Role::Read)).unwrap().commits[0];
    let limits = osis_base::Limits::new(osis_base::format::MAX_OBJECT_DEPTH, osis_base::format::MAX_BLOB);
    let v = osis_base::decode(&lp.peers[2].engine.run(|tx| tx.get_commit(&c)).unwrap().unwrap().encode(), &limits).unwrap();
    let keys = osis_blob::Certificates { commits: vec![v], records: Vec::new() };
    assert_eq!(lp.peers[0].engine.take_holder_keys(&t, &keys, None).unwrap(), 0);
    assert!(lp.peers[0].engine.header(&c).is_none(), "the grant on X not kept");
}

/// Peer 0's asks on `g`: (holder, met).
fn asks(lp: &mut LocalPeer, g: Tid) -> Vec<(Tid, bool)> {
    lp.peers[0].engine.core.ix.reseal_asks.iter().filter(|((a, _), _)| *a == g).map(|((_, m), k)| (*m, k.met)).collect()
}

/// Peer 0 takes a report from holder `m` on `g` (no keys) and runs a pass end's re-seals.
fn report_and_pass(lp: &mut LocalPeer, g: Tid, m: Tid) {
    let s = lp.peers[0].engine.sync_ids(&g).unwrap()[0].id;
    assert!(lp.peers[0].engine.take_stranded(&s, &m, &osis_blob::Certificates::default()).unwrap(), "asked");
    lp.peers[0].engine.reseal_run(&g).unwrap();
}

// spec/permissions.md §3 (Re-seal: none to a holder whose grant it may finalize), §4 (stranded):
// an ask of a holder whose grant ended goes with the finalize the pass end writes, unmet.
#[test]
fn an_ended_holders_ask_goes_with_its_finalize_spec_permissions_4() {
    let (mut lp, g, tids) = until_granted();
    lp.peers[0].clock.advance(2_000);
    report_and_pass(&mut lp, g, tids[1]);
    assert!(!lp.peers[0].engine.core.key_holders(&g).iter().any(|x| x.0 == tids[1]), "finalized");
    assert_eq!(asks(&mut lp, g), Vec::new(), "its ask gone");
}

// spec/permissions.md §4 (stranded): an ask met is kept while its holder is current (the same
// report asks nothing more), and goes once the holder is removed: asks are bounded by the current
// holders, not by every holder there was.
#[test]
fn a_met_ask_goes_with_its_holder_spec_permissions_4() {
    let (mut lp, g, tids) = granted(2, &[(1, Role::Read)]);
    report_and_pass(&mut lp, g, tids[1]);
    assert_eq!(asks(&mut lp, g), vec![(tids[1], true)], "met");
    lp.peers[0].engine.lower(&g, &crate::flows::Lowering { holder: tids[1], new: None, retain: None }).unwrap();
    lp.peers[0].engine.reseal_run(&g).unwrap();
    assert_eq!(asks(&mut lp, g), Vec::new(), "gone with the holder");
}

/// G, an independent thing of peer 0's, granting peer 1 read until a second on; synced.
fn until_granted() -> (LocalPeer, Tid, Vec<Tid>) {
    let (lp, (g, tids)) = LocalPeer::cached("rotation::tests_stranded::until_granted", || {
        let mut lp = synced(2);
        let tids: Vec<Tid> = (0..2).map(|i| lp.peers[i].engine.tid()).collect();
        let g = independent_thing(&mut lp, 0);
        let until = lp.peers[0].engine.now().0 + 1_000;
        lp.peers[0].engine.grant(&g, &tids[1], &osis_schema::core_types::Grant { until: Some(osis_base::Time(until)), ..grant(Role::Read) }).unwrap();
        lp.sync_all().unwrap();
        (lp, (g, tids))
    });
    (lp, g, tids)
}

// spec/crypto.md §4 (Encrypting under: a grant past its `until` that this node may finalize is
// finalized before its next commit encrypting under the actor): whether a body can be wrapped for
// S reads the clock with a wake at the grant's `until`, so a reader following it is due then with
// nothing else moving, and judges it unwrappable until the finalize is written.
#[test]
fn whether_a_body_wraps_moves_at_a_grants_until_spec_crypto_4() {
    let (mut lp, g, _) = until_granted();
    let mut m = crate::Mutation::new();
    m.set(g, &osis_base::Ak::new("x:m.0").unwrap(), &osis_base::Value::Int(1)).unwrap();
    let c = lp.peers[0].commit(m).unwrap().unwrap();
    let s = lp.peers[0].engine.sync_ids(&g).unwrap()[0].id;
    let e = &mut lp.peers[0].engine;
    let mut fx: osis_base::memo::Effects<(), bool> = osis_base::memo::Effects::new("wraps");
    fx.want(());
    assert_eq!(fx.settle(&(), || { let held = e.commit_blobs(&c).unwrap(); e.may_log(&s, &crate::sync::BodyId::unit(c), &held).unwrap() }), Some((None, true)), "wraps before the until");
    assert!(fx.due().is_empty());
    lp.peers[0].clock.advance(2_000);
    let e = &mut lp.peers[0].engine;
    let now = e.now();
    e.set_now(now);
    // as sync's driver does before each module's `due` (`Engine::follow`)
    e.follow().unwrap();
    assert_eq!(fx.due(), vec![()], "due at the until");
    assert_eq!(fx.settle(&(), || { let held = e.commit_blobs(&c).unwrap(); e.may_log(&s, &crate::sync::BodyId::unit(c), &held).unwrap() }), Some((Some(true), false)), "the finalize is owed first");
}

/// Peer 1 writes again an independent thing W it makes, unknown to peer 0 (D): (W, D, D's
/// bytes). D pends at peer 0 for W's record.
fn on_unknown(lp: &mut LocalPeer, v: &str) -> (Tid, CommitId, Vec<u8>) {
    let w = independent_thing(lp, 1);
    let mut m = crate::Mutation::new();
    m.set(w, &osis_base::Ak::new("x:a.0").unwrap(), &osis_base::Value::Str(v.into())).unwrap();
    let e1 = &mut lp.peers[1].engine;
    let d = e1.commit(m).unwrap().unwrap();
    (w, d, e1.package(&d).unwrap().unwrap().bytes)
}


// spec/commits.md §4 Pending storage (a stranded report carries while it is the newest on its
// sync ID and its holder is current), §5 What a held thing needs: D1, D2 and D3 pend at peer 0
// for their things' records, carried by holder M's report on G; D2 also by an entry. A newer
// report on G's sync ID carrying none of them forgets D1 and un-roots its W1, D2 staying for its
// entry; D3, carried again by the newer report, goes once M is no holder of G.
#[test]
fn a_report_letting_go_forgets_what_only_it_carries_spec_commits_4() {
    use crate::apply::carriers::Carrier;
    let (mut lp, g, tids) = granted(2, &[(1, Role::Read)]);
    let m = tids[1];
    let s = lp.peers[0].engine.sync_ids(&g).unwrap()[0].id;
    let k = Carrier::Report { actor: g, sync_id: s, holder: m };
    let (w1, d1, b1) = on_unknown(&mut lp, "1");
    let (w2, d2, b2) = on_unknown(&mut lp, "2");
    let (w3, d3, b3) = on_unknown(&mut lp, "3");
    for b in [&b1, &b2] {
        lp.peers[0].engine.ingest_valid(b, Some(k)).unwrap();
    }
    lp.peers[0].receive(&b2, Vec::new()).unwrap();
    assert!([d1, d2].iter().all(|d| lp.peers[0].engine.pends(d)) && awaited_at(&lp.peers[0].engine, &w1));
    let mut keys = osis_blob::Certificates::default();
    keys.commits.push(osis_base::decode(&b3, &osis_base::Limits::new(osis_base::format::MAX_OBJECT_DEPTH, osis_base::format::MAX_BLOB)).unwrap());
    // the newer report: D3 rides it alone (off M's chain, so it is not taken from it)
    lp.peers[0].engine.take_stranded(&s, &m, &keys).unwrap();
    lp.peers[0].engine.ingest_valid(&b3, Some(k)).unwrap();
    lp.peers[0].engine.settle_needs().unwrap();
    let e0 = &mut lp.peers[0].engine;
    assert!(!e0.pends(&d1) && !awaited_at(&lp.peers[0].engine, &w1), "D1 goes with the report replaced");
    let e0 = &mut lp.peers[0].engine;
    assert_eq!(e0.pending_carriers(&d2), vec![Carrier::Entry], "D2 kept by its entry");
    assert_eq!(e0.pending_carriers(&d3), vec![k], "D3 carried by the newer report");
    e0.lower(&g, &crate::flows::Lowering { holder: m, new: None, retain: None }).unwrap();
    e0.reseal_run(&g).unwrap();
    e0.settle_needs().unwrap();
    assert!(!lp.peers[0].engine.pends(&d3) && !awaited_at(&lp.peers[0].engine, &w3), "D3 goes with its holder");
    assert!(lp.peers[0].engine.pends(&d2) && awaited_at(&lp.peers[0].engine, &w2));
}

fn awaited_at(e: &crate::Engine, w: &Tid) -> bool {
    e.core.ix.pend_on.contains_key(&crate::apply::Wake::Record(*w))
}
