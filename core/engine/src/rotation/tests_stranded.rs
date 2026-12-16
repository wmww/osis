//! Stranded reports at the receiver (spec/sync-status.md §4 Stranded, spec/keys.md §14 Re-seal): the holder
//! keys a report brings are taken along the holder's authority chain alone, and the re-seal it
//! asks for writes over whatever box is there; a writer left without the current epochs rotates
//! (spec/keys.md §13 Before encrypting, stranded).

#![allow(clippy::unwrap_used)]
use super::tests::{grant, granted, put_on, reads_key, sealable_actor, synced};
use crate::local_peer::LocalPeer;
use osis_base::{CommitId, Role, Tid};
use osis_schema::core_types::{StrandAct, StrandedBy};
use std::collections::BTreeSet;

/// Peer 2's holder T holds read on G, a thing of peer 0's; everyone synced. (lp, G, T)
fn holder_on_g() -> (LocalPeer, Tid, Tid) {
    let (lp, (g, t)) = LocalPeer::cached("rotation::tests_stranded::holder_on_g", || {
        let mut lp = synced(3);
        let t = sealable_actor(&mut lp, 2);
        lp.sync_all().unwrap();
        let g = sealable_actor(&mut lp, 0);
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

// spec/sync-status.md §4 (stranded), spec/keys.md §12 (Reported): the receiver takes the holder
// keys as evidence; a node gone from the holder learns its keyset only so. T rotates
// unseen by peer 0; the holder keys of T from peer 2 bring T's new keyset to peer 0.
#[test]
fn holder_keys_bring_the_holders_new_keyset() {
    let (mut lp, _, t) = holder_on_g();
    let k = lp.peers[2].engine.rotate_leaving_out(&t, &[Role::Read], &[]).unwrap().unwrap();
    assert!(lp.peers[0].engine.header(&k).is_none(), "peer 0 lacks T's new keyset");
    let keys = lp.peers[2].engine.holder_keys(&t).unwrap();
    assert!(ids_of(&keys).contains(&k));
    assert!(lp.peers[0].engine.take_holder_keys(&t, &keys, None).unwrap() > 0);
    assert!(lp.peers[0].engine.current_keys(&t).unwrap().contains(&k), "T's new keyset taken");
}

// spec/sync-status.md §4 (stranded), spec/wire.md §9 Holder keys: a receiver that knows nothing
// of the holder takes its keys (a stranger granting from outside): the chain grows as each record
// is learned, and the steps placing the keys a chain commit lists (its author's) come with it.
// Peer 1, apart from peer 0, takes the keys of a thing peer 0's node minted.
#[test]
fn holder_keys_reach_a_receiver_knowing_nothing_of_the_chain() {
    let mut lp = crate::local_peer::LocalPeer::new_apart(2, 0, super::tests::T0).unwrap();
    let me = lp.peers[0].engine.tid();
    let mut m = crate::Mutation::new();
    let t = lp.peers[0].engine.new_thing(&mut m, me);
    lp.peers[0].commit(m).unwrap();
    lp.peers[0].engine.set_actor(&t, true).unwrap();
    let keys = lp.peers[0].engine.holder_keys(&t).unwrap();
    assert!(!lp.peers[1].engine.knows(&me), "peer 1 knows nothing of the chain");
    lp.peers[1].engine.take_holder_keys(&t, &keys, None).unwrap();
    assert_eq!(lp.peers[1].engine.current_keys(&t).unwrap(), lp.peers[0].engine.current_keys(&t).unwrap(), "T's keys taken");
}

// spec/sync-status.md §4 (stranded): nothing off the holder's authority chain is taken (peer
// input never causes unbounded storage, spec/sync.md §2 Bounded input). A report naming T that
// carries the role commits and record of X (and the step of X's mint admin, on T's chain too), a thing of peer 2's peer 0 never saw, leaves peer 0
// none of them; X's keys named under X itself are taken only as a holder's (X holds nothing).
#[test]
fn holder_keys_take_nothing_off_the_chain() {
    let (mut lp, _, t) = holder_on_g();
    // not shown to peer 0
    let x = super::tests::target_thing(&mut lp, 2);
    let keys = lp.peers[2].engine.holder_keys(&x).unwrap();
    let on_x = |c: &CommitId| lp.peers[2].engine.header(c).is_some_and(|h| h.aspects.iter().any(|a| a.tid == x));
    let mut ids = ids_of(&keys);
    ids.retain(|c| lp.peers[0].engine.header(c).is_none() && on_x(c));
    assert!(!ids.is_empty() && !lp.peers[0].engine.knows(&x));
    lp.peers[0].engine.take_holder_keys(&t, &keys, None).unwrap();
    assert_eq!(held(&lp, 0, &ids), 0, "X's commits not kept");
    assert!(!lp.peers[0].engine.knows(&x), "X's record not kept");
}

/// Peer 1, a writer of `g`, rotates `roles` boxing only those of `boxed` (peers), and `junk`
/// a junk box (`Engine::rotate_boxing_junk`). Returns the new read epoch.
fn hostile_rotation(lp: &mut LocalPeer, g: Tid, roles: &[Role], boxed: &[usize], junk: Option<usize>) -> osis_crypto::Epoch {
    let tid = |i: &usize| lp.peers[*i].engine.tid();
    let (boxed, junk): (Vec<Tid>, Vec<Tid>) = (boxed.iter().map(tid).collect(), junk.iter().map(tid).collect());
    lp.peers[1].engine.rotate_boxing_junk(&g, roles, &boxed, &junk).unwrap()
}

/// Whether peer `i` holds the secret of a current read epoch of `g`.
fn reads_current(lp: &LocalPeer, i: usize, g: Tid) -> bool {
    let e = lp.peers[i].engine.epochs(&g).unwrap();
    e.read.current().iter().any(|x| e.read.secret(x).is_some())
}

// spec/keys.md §14 (Re-seal), spec/sync-status.md §4 (stranded): a re-seal a Stranded message
// asks for writes the holder's boxes at every current epoch held, whatever box is there. A writer
// rotates boxing peer 0 and itself, and reader 2 a junk box at its own keyset; peer 0 holds the
// epoch, so only an ask re-seals 2, over the junk box (failed: a box at the keyset Seal gives
// counted as met, and 2 stayed stranded while 0 held the epoch).
#[test]
fn an_asked_reseal_writes_over_a_junk_box() {
    let (mut lp, g, tids) = granted(3, &[(1, Role::Write), (2, Role::Read)]);
    hostile_rotation(&mut lp, g, &[Role::Read], &[0, 1], Some(2));
    lp.sync_all().unwrap();
    assert!(reads_current(&lp, 0, g) && !reads_current(&lp, 2, g), "2 stranded, 0 not");
    lp.peers[0].engine.run_upkeep(&g).unwrap();
    lp.sync_all().unwrap();
    assert!(!reads_current(&lp, 2, g), "the trigger sees a box: no re-seal");
    report(&mut lp, g, tids[2]);
    lp.sync_all().unwrap();
    assert!(reads_current(&lp, 2, g), "the asked re-seal, at once, left the junk box");
}

// spec/sync-status.md §4 (stranded): an ask is keyed by the holder's current key commits and the
// thing's current epochs. Met once, the same holder stranded again by a later junk rotation asks
// again (failed: keyed by the key commits alone, the second ask asked nothing).
#[test]
fn a_holder_stranded_again_asks_again() {
    let (mut lp, g, tids) = granted(3, &[(1, Role::Write), (2, Role::Read)]);
    for _ in 0..2 {
        hostile_rotation(&mut lp, g, &[Role::Read], &[0, 1], Some(2));
        lp.sync_all().unwrap();
        assert!(!reads_current(&lp, 2, g), "2 stranded");
        report(&mut lp, g, tids[2]);
        lp.sync_all().unwrap();
        assert!(reads_current(&lp, 2, g), "re-sealed");
    }
}

// spec/sync-status.md §4 (When), spec/keys.md §15 (Lost access): a node that holds its loss of
// read, its drop waiting for its pass, is no reader: stranded nowhere on the thing, though it
// holds no current read epoch. Reader 2, left out of a rotation, is stranded; removed, it is not
// (failed: told stranded, `LeftOut`, at the pass that then dropped what it held).
#[test]
fn a_reader_that_lost_read_is_not_stranded() {
    let (mut lp, g, tids) = granted(3, &[(1, Role::Write), (2, Role::Read)]);
    hostile_rotation(&mut lp, g, &[Role::Read], &[0, 1], None);
    lp.sync_all().unwrap();
    let s = crate::sync::Unit::thing(g);
    assert!(lp.peers[2].engine.stranded(&s).unwrap().is_some(), "left out: stranded");
    lp.peers[0].engine.lower(&g, &crate::flows::Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    lp.sync(0, 2).unwrap();
    assert!(lp.peers[2].engine.lost_due(&g).unwrap(), "2 holds its removal, its drop not made");
    assert!(lp.peers[2].engine.stranded(&s).unwrap().is_none(), "lost read: not stranded");
}

// spec/keys.md §13 (Before encrypting, stranded): a writer rotates sync, read and write boxing
// itself alone, stranding writer 0 and reader 2; 0's upkeep, writing nothing, rotates every role
// it lacks, boxing every holder, so 2 reads 0's next write. One rotation: 0 holds the epochs it
// made, so its next upkeep is due nothing. Fails with the rule undone: 0 rotated only before a
// write, read alone.
#[test]
fn a_stranded_writer_rotates_at_its_upkeep() {
    let (mut lp, g, _) = granted(3, &[(1, Role::Write), (2, Role::Read)]);
    let roles = [Role::Sync, Role::Read, Role::Write];
    hostile_rotation(&mut lp, g, &roles, &[1], None);
    lp.sync_all().unwrap();
    assert!(!reads_current(&lp, 0, g) && !reads_current(&lp, 2, g), "0 and 2 stranded");
    let n = lp.peers[0].engine.run_upkeep(&g).unwrap().commits.len();
    assert_eq!(n, 1, "one rotation");
    let e = lp.peers[0].engine.epochs(&g).unwrap();
    for r in roles {
        assert!(e.role(r).current().iter().all(|x| e.role(r).secret(x).is_some()), "{r:?} not rotated");
    }
    assert_eq!(lp.peers[0].engine.run_upkeep(&g).unwrap().commits.len(), 0, "due nothing more");
    lp.sync_all().unwrap();
    assert!(reads_current(&lp, 2, g), "2 still stranded");
    put_on(&mut lp, 0, g, "k", 1);
    lp.sync_all().unwrap();
    assert!(reads_key(&mut lp, 2, g, "k"), "2 reads 0's write");
}

// spec/keys.md §13 (stranded), notes/keys.md (Lockouts, Cost): two writers stranded
// at once each rotate once; their epochs stand concurrent, each boxing the other, so neither is
// stranded after and neither rotates again: no rotation war.
#[test]
fn two_stranded_writers_rotate_once_each() {
    let (mut lp, g, _) = granted(4, &[(1, Role::Write), (2, Role::Read), (3, Role::Write)]);
    hostile_rotation(&mut lp, g, &[Role::Read], &[1], None);
    lp.sync_all().unwrap();
    let n0 = lp.peers[0].engine.run_upkeep(&g).unwrap().commits.len();
    let n3 = lp.peers[3].engine.run_upkeep(&g).unwrap().commits.len();
    assert_eq!((n0, n3), (1, 1), "each stranded writer rotates once");
    lp.sync_all().unwrap();
    for i in [0, 2, 3] {
        assert!(reads_current(&lp, i, g), "peer {i} stranded");
    }
    for i in [0, 3] {
        let before = lp.peers[i].engine.epochs(&g).unwrap().read.current();
        lp.peers[i].engine.run_upkeep(&g).unwrap();
        assert_eq!(lp.peers[i].engine.epochs(&g).unwrap().read.current(), before, "peer {i} rotates again");
    }
}

fn stranded_by(lp: &mut LocalPeer, i: usize, g: Tid) -> BTreeSet<StrandedBy> {
    lp.peers[i].engine.stranded(&crate::sync::Unit::thing(g)).unwrap().expect("stranded").by
}

fn did(who: Tid, did: StrandAct) -> StrandedBy {
    StrandedBy { party: osis_base::Weak(who), did }
}

// spec/sync-status.md §3: a reader a rotation boxed nothing names its rotator, as leaving it out.
#[test]
fn a_stranding_names_its_rotator() {
    let (mut lp, g, tids) = granted(3, &[(1, Role::Write), (2, Role::Read)]);
    hostile_rotation(&mut lp, g, &[Role::Read], &[0, 1], None);
    lp.sync_all().unwrap();
    assert_eq!(stranded_by(&mut lp, 2, g), BTreeSet::from([did(tids[1], StrandAct::LeftOut)]));
}

/// Writer 1 rotates read leaving reader 2 out; writer 3 then writes 2 a box at the new epoch that
/// opens nothing (2's box of the epoch before). (lp, G, tids)
fn junk_at_anothers_epoch() -> (LocalPeer, Tid, Vec<Tid>) {
    let (mut lp, g, tids) = granted(4, &[(1, Role::Write), (2, Role::Read), (3, Role::Write)]);
    let key = |e: &osis_crypto::Epoch| osis_keys::aspects::box_key(tids[2], Role::Read, e);
    let old = lp.peers[3].engine.epochs(&g).unwrap().read.newest_held().unwrap().0;
    let stale = lp.peers[3].engine.get_typed(&g, &osis_schema::core_types::SECRETS).unwrap().unwrap().boxes[&key(&old)].clone();
    let e = hostile_rotation(&mut lp, g, &[Role::Read], &[0, 1, 3], None);
    lp.sync_all().unwrap();
    let mut m = crate::Mutation::new();
    let w = osis_keys::SecretsWrite { boxes: [(key(&e), stale)].into(), ..Default::default() };
    crate::flows::put_secrets(&mut m, g, &w, false).unwrap();
    lp.peers[3].commit(m).unwrap();
    lp.sync_all().unwrap();
    assert!(!reads_current(&lp, 2, g), "2 stranded");
    (lp, g, tids)
}

// spec/sync-status.md §3: writer 3 writes reader 2 a box at writer 1's epoch that opens nothing
// (2's box of the epoch before). 2 holds 3's box: it names 3, who wrote it, not 1's rotation
// (failed: the rotators of the epochs lacked named 1, framed by any writer junking a box at its
// epoch).
#[test]
fn a_stranding_names_the_bad_boxs_writer_not_the_rotator() {
    let (mut lp, g, tids) = junk_at_anothers_epoch();
    assert_eq!(stranded_by(&mut lp, 2, g), BTreeSet::from([did(tids[3], StrandAct::BadBox)]));
}

// spec/sync-status.md §3: writer 3 writes reader 2 a box at writer 1's epoch, then removes it. 2
// names 3 as removing its box, not 1 (failed: the rotator named as leaving 2 out, which a removal
// of a box it wrote would frame).
#[test]
fn a_stranding_names_who_removed_the_box() {
    let (mut lp, g, tids) = junk_at_anothers_epoch();
    let k = lp.peers[2].engine.stranded(&crate::sync::Unit::thing(g)).unwrap().unwrap().lacks.into_iter().next().unwrap();
    let w = osis_keys::SecretsWrite { removed: [osis_keys::aspects::box_key(tids[2], Role::Read, &k)].into(), ..Default::default() };
    let mut m = crate::Mutation::new();
    crate::flows::put_secrets(&mut m, g, &w, false).unwrap();
    lp.peers[3].commit(m).unwrap();
    lp.sync_all().unwrap();
    assert_eq!(stranded_by(&mut lp, 2, g), BTreeSet::from([did(tids[3], StrandAct::RemovedBox)]));
}

// spec/sync-status.md §4 (stranded): no grant write of anything off the chain. Peer 0 knows X, a
// thing of peer 2's on no path to T; a report naming T that carries a later grant on X leaves
// peer 0 without it.
#[test]
fn holder_keys_take_no_grant_write_off_the_chain() {
    let (mut lp, _, t) = holder_on_g();
    let x = sealable_actor(&mut lp, 2);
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

/// Peer 0 takes a report from holder `m` on `g` (no keys): its re-seal is made at once, with no
/// pass's end.
fn report(lp: &mut LocalPeer, g: Tid, m: Tid) {
    let s = crate::sync::Unit::thing(g);
    assert!(lp.peers[0].engine.take_stranded(&s, &m, &osis_blob::Certificates::default()).unwrap(), "asked");
}

// spec/keys.md §14 (Re-seal: none to a holder whose grant it may finalize), spec/sync-status.md §4 (stranded):
// an ask of a holder whose grant ended goes with the finalize the pass end writes, unmet.
#[test]
fn an_ended_holders_ask_goes_with_its_finalize() {
    let (mut lp, g, tids) = until_granted();
    lp.peers[0].clock.advance(2_000);
    report(&mut lp, g, tids[1]);
    assert_eq!(asks(&mut lp, g), vec![(tids[1], false)], "not re-sealed: its grant ended");
    lp.peers[0].engine.run_upkeep(&g).unwrap();
    assert!(!lp.peers[0].engine.core.key_holders(&g).iter().any(|x| x.0 == tids[1]), "finalized");
    assert_eq!(asks(&mut lp, g), Vec::new(), "its ask gone");
}

// spec/sync-status.md §4 (stranded): an ask met is kept while its holder is current (the same
// report asks nothing more), and goes once the holder is removed: asks are bounded by the current
// holders, not by every holder there was.
#[test]
fn a_met_ask_goes_with_its_holder() {
    let (mut lp, g, tids) = granted(2, &[(1, Role::Read)]);
    report(&mut lp, g, tids[1]);
    assert_eq!(asks(&mut lp, g), vec![(tids[1], true)], "met at once");
    lp.peers[0].engine.lower(&g, &crate::flows::Lowering { holder: tids[1], new: None, retain: None }).unwrap();
    lp.peers[0].engine.run_upkeep(&g).unwrap();
    assert_eq!(asks(&mut lp, g), Vec::new(), "gone with the holder");
}

// notes/principles.md (Removed is never held), spec/keys.md §14 (Re-seal): an asked re-seal is
// made at once, so a removed holder may ask a peer that has not seen its removal. It gets only
// epochs that peer holds, none past the removal: reader 2, stranded by writer 1, is removed by
// peer 0; 1 (not told) re-seals it, 0 refuses, and 2 never holds the removal's epoch.
#[test]
fn a_removed_holder_asking_a_lagging_peer_gets_no_epoch_past_its_removal() {
    let (mut lp, g, tids) = granted(3, &[(1, Role::Write), (2, Role::Read)]);
    hostile_rotation(&mut lp, g, &[Role::Read], &[0, 1], None);
    lp.sync_all().unwrap();
    assert!(!reads_current(&lp, 2, g), "2 stranded");
    let before = lp.peers[0].engine.epochs(&g).unwrap().read.current();
    lp.peers[0].engine.lower(&g, &crate::flows::Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    lp.peers[0].engine.run_upkeep(&g).unwrap();
    let after = lp.peers[0].engine.epochs(&g).unwrap().read.current();
    assert_ne!(before, after, "the removal rotated");
    let s = crate::sync::Unit::thing(g);
    let none = osis_blob::Certificates::default();
    assert!(!lp.peers[0].engine.take_stranded(&s, &tids[2], &none).unwrap(), "0 saw the removal: no ask");
    assert!(lp.peers[1].engine.take_stranded(&s, &tids[2], &none).unwrap(), "1 has not: asked");
    lp.sync_all().unwrap();
    let e = lp.peers[2].engine.epochs(&g).unwrap();
    assert!(after.iter().all(|x| e.read.secret(x).is_none()), "2 holds no epoch past its removal");
}

/// G, a thing of peer 0's, granting peer 1 read until a second on; synced.
fn until_granted() -> (LocalPeer, Tid, Vec<Tid>) {
    let (lp, (g, tids)) = LocalPeer::cached("rotation::tests_stranded::until_granted", || {
        let mut lp = synced(2);
        let tids: Vec<Tid> = (0..2).map(|i| lp.peers[i].engine.tid()).collect();
        let g = sealable_actor(&mut lp, 0);
        let until = lp.peers[0].engine.wall().0 + 1_000;
        lp.peers[0].engine.grant(&g, &tids[1], &osis_schema::core_types::Grant { until: Some(osis_base::Time(until)), ..grant(Role::Read) }).unwrap();
        lp.sync_all().unwrap();
        (lp, (g, tids))
    });
    (lp, g, tids)
}

// spec/keys.md §11 (Encrypting under: a grant past its `until` that this node may finalize is
// finalized before its next commit encrypting under the thing): whether a body can be wrapped for
// S reads the clock with a wake at the grant's `until`, so a reader following it is due then with
// nothing else moving, and judges it unwrappable until the finalize is written.
#[test]
fn whether_a_body_wraps_moves_at_a_grants_until() {
    let (mut lp, g, _) = until_granted();
    let mut m = crate::Mutation::new();
    m.set(g, &osis_base::Ak::new("x:m.0").unwrap(), &osis_base::Value::Int(1)).unwrap();
    let c = lp.peers[0].commit(m).unwrap().unwrap();
    let s = crate::sync::Unit::thing(g);
    let e = &mut lp.peers[0].engine;
    let mut fx: osis_base::memo::Effects<(), bool> = osis_base::memo::Effects::new("wraps");
    fx.want(());
    assert_eq!(fx.settle(&(), || { let held = e.commit_blobs(&c).unwrap(); e.may_log(&s, &crate::sync::BodyId::unit(c, None), &held).unwrap() }), Some((None, true)), "wraps before the until");
    assert!(fx.due().is_empty());
    lp.peers[0].clock.advance(2_000);
    let e = &mut lp.peers[0].engine;
    let now = e.wall();
    e.set_now(now);
    // as sync's driver does before each module's `due` (`Engine::follow`)
    e.follow().unwrap();
    assert_eq!(fx.due(), vec![()], "due at the until");
    assert_eq!(fx.settle(&(), || { let held = e.commit_blobs(&c).unwrap(); e.may_log(&s, &crate::sync::BodyId::unit(c, None), &held).unwrap() }), Some((Some(true), false)), "the finalize is owed first");
}

/// Peer 1 writes again a thing W it makes, unknown to peer 0 (D): (W, D, D's
/// bytes). D pends at peer 0 for W's record.
fn on_unknown(lp: &mut LocalPeer, v: &str) -> (Tid, CommitId, Vec<u8>) {
    let me = lp.peers[1].engine.tid();
    let mut m = crate::Mutation::new();
    let w = lp.peers[1].engine.new_thing(&mut m, me);
    lp.peers[1].commit(m).unwrap();
    lp.peers[1].engine.set_actor(&w, true).unwrap();
    lp.hold(w);
    let mut m = crate::Mutation::new();
    m.set(w, &osis_base::Ak::new("x:a.0").unwrap(), &osis_base::Value::Str(v.into())).unwrap();
    let e1 = &mut lp.peers[1].engine;
    let d = e1.commit(m).unwrap().unwrap();
    (w, d, e1.package(&d).unwrap().unwrap().bytes)
}


// spec/commits.md §4 Pending storage (a stranded report carries while it is the newest on its
// unit and its holder is current), spec/history.md §12 What a held thing needs: D1, D2 and D3 pend at peer 0
// for their things' records, carried by holder M's report on G; D2 also by an entry. A newer
// report on G's unit carrying none of them forgets D1 and un-roots its W1, D2 staying for its
// entry; D3, carried again by the newer report, goes once M is no holder of G.
#[test]
fn a_report_letting_go_forgets_what_only_it_carries() {
    use crate::apply::carriers::Carrier;
    let (mut lp, g, tids) = granted(2, &[(1, Role::Read)]);
    let m = tids[1];
    let s = crate::sync::Unit::thing(g);
    let k = Carrier::Report { thing: g, holder: m };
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
    e0.run_upkeep(&g).unwrap();
    e0.settle_needs().unwrap();
    assert!(!lp.peers[0].engine.pends(&d3) && !awaited_at(&lp.peers[0].engine, &w3), "D3 goes with its holder");
    assert!(lp.peers[0].engine.pends(&d2) && awaited_at(&lp.peers[0].engine, &w2));
}

fn awaited_at(e: &crate::Engine, w: &Tid) -> bool {
    e.core.ix.awaits.contains_key(&crate::apply::Await::Record(*w))
}

// spec/validity.md §5.2 Own writes, spec/keys.md §14 Re-seal: a report taken partway through a
// batch is answered at its end, on the reading the batch leaves. Lagging writer 1 takes reader
// 2's report and 2's removal in one batch: the report alone would have it re-seal 2; with both
// it re-seals nothing.
#[test]
fn a_report_and_its_holders_removal_in_one_batch_reseal_nothing() {
    let (mut lp, g, tids) = granted(3, &[(1, Role::Write), (2, Role::Read)]);
    hostile_rotation(&mut lp, g, &[Role::Read], &[0, 1], None);
    lp.sync_all().unwrap();
    assert!(!reads_current(&lp, 2, g), "2 stranded");
    lp.peers[0].engine.lower(&g, &crate::flows::Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    lp.peers[0].engine.run_upkeep(&g).unwrap();
    // peer 1's own commits on G's secrets: its re-seals
    let reseals = |lp: &LocalPeer| {
        let e = &lp.peers[1].engine;
        e.commit_ids().into_iter().filter(|c| e.header(c).is_some_and(|h| h.author == tids[1] && h.aspects.iter().any(|a| a.tid == g && a.ak.as_str() == "secrets.0"))).count()
    };
    let was = reseals(&lp);
    lp.peers[1].engine.begin_batch();
    assert!(lp.peers[1].engine.take_stranded(&crate::sync::Unit::thing(g), &tids[2], &osis_blob::Certificates::default()).unwrap(), "asked");
    assert_eq!(reseals(&lp), was, "nothing written partway through the batch");
    lp.sync(0, 1).unwrap();
    lp.peers[1].engine.end_batch().unwrap();
    assert_eq!(reseals(&lp), was, "2 removed: no re-seal");
}
