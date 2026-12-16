//! Content another wrote, encrypted again (spec/keys.md §17 Passing on; `per_unit::opened`).
//! Peers: 0 = A (mint admin), 1 = a2 (admin), 2 = M (reader), 3 = R (admin), 4 = V (admin).
//! a2 removes M (W, with its rotation); R, holding W, rotates read (e_R, naming W, boxing V and
//! not M) and writes "w" under e_R. What M observes: whether it reads "w".

#![allow(clippy::unwrap_used)]
use super::tests::{commit_ids, grant, granted, newest_read, rotate_leaving_out, send_skipping};
use crate::Mutation;
use crate::flows::Lowering;
use crate::local_peer::{LocalPeer, SealedPackage};
use crate::sync::HeldBlob;
use osis_base::{Ak, BlobId, CommitId, Role, Tid, Value};
use osis_crdt::{Op, PathOp, PathSeg};
use std::collections::BTreeSet;

const A: usize = 0;
const A2: usize = 1;
const M: usize = 2;
const R: usize = 3;
const V: usize = 4;

fn x() -> Ak {
    Ak::new("x:m.0").unwrap()
}

/// Peer `i` puts `k` on `g`'s `x:m.0`: the commit.
fn put(lp: &mut LocalPeer, i: usize, g: Tid, k: &str) -> CommitId {
    lp.advance(7);
    let mut m = Mutation::new();
    m.op(g, &x(), PathOp { path: vec![PathSeg::Key(Value::Str(k.into()))], op: Op::Put(Value::Int(1)) }).unwrap();
    lp.peers[i].commit(m).unwrap().unwrap()
}

/// Whether peer `i` reads key `k` on `g`'s `x:m.0`.
fn reads(lp: &mut LocalPeer, i: usize, g: Tid, k: &str) -> bool {
    matches!(lp.peers[i].engine.get(&g, &x()).unwrap(), Some(Value::Map(m)) if m.contains_key(&Value::Str(k.into())))
}

/// The shape above, `lowered`: A first lowers a2 to write (D), which only A holds, so W
/// applies nowhere D is held. Returns the peers, g, W's commits, e_R, w and R's sealed entry
/// of w (the encryption it logs).
fn shape(lowered: bool) -> (LocalPeer, Tid, BTreeSet<CommitId>, osis_crypto::Epoch, CommitId, Vec<SealedPackage>) {
    shape_of(5, lowered)
}

/// `shape` among `n` peers (those past V granted nothing): built once per process, a copy each call.
fn shape_of(n: usize, lowered: bool) -> (LocalPeer, Tid, BTreeSet<CommitId>, osis_crypto::Epoch, CommitId, Vec<SealedPackage>) {
    let (lp, (g, w_commits, e_r, w, entry)) = LocalPeer::cached(&format!("rotation::tests_reseal::shape/{n}/{lowered}"), || {
        let (lp, g, w_commits, e_r, w, entry) = build_shape(n, lowered);
        (lp, (g, w_commits, e_r, w, entry))
    });
    (lp, g, w_commits, e_r, w, entry)
}

/// `shape` with V holding everything R holds but W (a peer withholds it): e_R held at V by its
/// box, not established.
fn shape_at_v() -> (LocalPeer, Tid, BTreeSet<CommitId>, osis_crypto::Epoch, CommitId, Vec<SealedPackage>) {
    let (mut lp, g, w_commits, e_r, w, entry) = shape(false);
    send_skipping(&mut lp, R, V, &w_commits.iter().copied().chain([w]).collect());
    (lp, g, w_commits, e_r, w, entry)
}

fn build_shape(n: usize, lowered: bool) -> (LocalPeer, Tid, BTreeSet<CommitId>, osis_crypto::Epoch, CommitId, Vec<SealedPackage>) {
    let (mut lp, g, tids) = granted(n, &[(A2, Role::Admin), (M, Role::Read), (R, Role::Admin), (V, Role::Admin)]);
    if lowered {
        lp.peers[A].engine.lower(&g, &Lowering { holder: tids[A2], new: Some(grant(Role::Write)), retain: None }).unwrap();
    }
    lp.peers[A2].clock.advance(5_000);
    let before = commit_ids(&mut lp, A2);
    lp.peers[A2].engine.lower(&g, &Lowering { holder: tids[M], new: None, retain: None }).unwrap();
    let w_commits: BTreeSet<CommitId> = commit_ids(&mut lp, A2).difference(&before).copied().collect();
    lp.sync(A2, R).unwrap();
    lp.peers[R].clock.advance(10_000);
    rotate_leaving_out(&mut lp, R, g, &BTreeSet::from([Role::Read]), &[]);
    let e_r = newest_read(&lp, R, g).unwrap();
    let w = put(&mut lp, R, g, "w");
    let entry = lp.sealed(R, &[w]).unwrap();
    assert!(!entry.is_empty(), "R seals its write");
    (lp, g, w_commits, e_r, w, entry)
}

/// V's fresh encryption of `w` (as node-sync places a body with no encryption of it held, or
/// logs it again) delivered to M: whether V sealed anything and whether M reads "w".
fn v_reseals_to_m(lp: &mut LocalPeer, g: Tid, w: CommitId) -> (bool, bool) {
    let pks = lp.sealed(V, &[w]).unwrap();
    let sealed = pks.iter().any(|p| p.id == w);
    lp.deliver_sealed(M, &pks).unwrap();
    (sealed, reads(lp, M, g, "w"))
}

// spec/permissions.md, No taking back (removing a holder never re-encrypts existing content; it
// stops reading new content once a writer has written after the removal), spec/keys.md §17
// (Passing on): V holds e_R's secret by its box but not W (a peer withholds it), so e_R is not
// established there. Its fresh encryption of R's write, opened from R's entry, does not go
// under V's own epoch (which M holds); once W arrives V seals it again, and M reads it never.
#[test]
fn reseal_without_the_removal_leaks_nothing() {
    let (mut lp, g, w_commits, e_r, w, entry) = shape_at_v();
    lp.deliver_sealed(V, &entry).unwrap();
    assert!(reads(&mut lp, V, g, "w"), "V reads w by e_R's box");
    let at_v = lp.peers[V].engine.epochs(&g).unwrap();
    assert!(at_v.read.secret(&e_r).is_some() && !at_v.read.is_established(&e_r), "e_R held, not established at V");
    let (sealed, leak) = v_reseals_to_m(&mut lp, g, w);
    assert!(!leak, "M reads R's write through V's fresh encryption");
    assert!(!sealed, "V seals w with e_R not established");
    // given R's entry's sections (a fresh encryption logged again), V copies them verbatim:
    // a new blob, R's section under e_R, which M does not open
    let e = &entry.iter().find(|p| p.id == w).unwrap().entries[0];
    let v = &mut lp.peers[V].engine;
    let key = e.wraps.iter().find_map(|(a, wr)| osis_blob::unwrap_any(v.opening_secrets_of(a).iter(), &e.id, wr).map(|x| x.1)).unwrap();
    let sections = v.open_commit(&e.blob, &key).unwrap().sections;
    let body = v.bodies(&w).unwrap().remove(0);
    let again = v.seal(&body, osis_blob::Class::Durable, &sections, &mut osis_crypto::SeededRng::from_u64(5)).unwrap().expect("sealed from R's sections");
    assert_ne!(again.id, e.id, "a fresh blob");
    assert!(lp.peers[V].engine.open_commit(&again.blob, &again.key).unwrap().sealed.is_empty(), "V opens it");
    assert!(lp.peers[M].engine.open_commit(&again.blob, &again.key).unwrap().commit.parts.is_empty(), "M opens nothing of it");
    // W arrives: e_R established, V seals the write again, and M still reads nothing of it
    w_arrives(&mut lp, g, &w_commits, &e_r);
    let (sealed, leak) = v_reseals_to_m(&mut lp, g, w);
    assert!(sealed, "V seals w once e_R is established");
    assert!(!leak, "M reads R's write once V holds W");
}

// spec/keys.md §9 (Established), §11 (Writing): R grants N (peer 5) write without history (a new
// epoch, naming W); N gets R's commits but W, so the one read secret it holds is not established.
// N reports read, not write, and its write is refused; once W arrives it reports write and writes.
#[test]
fn a_writer_holding_no_established_secret_reports_read_until_it_does() {
    const N: usize = 5;
    let (mut lp, g, w_commits, _, _, _) = shape_of(6, false);
    let n = lp.peers[N].engine.tid();
    lp.peers[R].engine.grant_with(&g, &n, &grant(Role::Write), crate::flows::grants::History::None).unwrap();
    send_skipping(&mut lp, R, N, &w_commits);
    let at_n = lp.peers[N].engine.epochs(&g).unwrap();
    let held = at_n.read.held_newest_first();
    assert!(held.len() == 1 && !at_n.read.is_established(&held[0].0), "N holds one read secret, not established: {}", held.len());
    assert_eq!(lp.peers[N].engine.role_on(&g).unwrap(), Some(Role::Read));
    let mut m = Mutation::new();
    m.set(g, &x(), &Value::Int(1)).unwrap();
    assert!(matches!(lp.peers[N].commit(m), Err(crate::Error::Permission { tid, .. }) if tid == g));
    for pk in lp.packages_for(A2, N).unwrap().into_iter().filter(|p| w_commits.contains(&p.id)) {
        let _ = lp.deliver(N, &pk);
    }
    assert_eq!(lp.peers[N].engine.role_on(&g).unwrap(), Some(Role::Write));
    put(&mut lp, N, g, "n");
}

// spec/keys.md §17 (Passing on), spec/sync-compaction.md §1: V's snapshot of the aspect holding
// R's write is V's own commit, under V's epoch: it waits while e_R is not established at V.
#[test]
fn snapshot_without_the_removal_leaks_nothing() {
    let (mut lp, g, w_commits, e_r, _, entry) = shape_at_v();
    lp.deliver_sealed(V, &entry).unwrap();
    let s = lp.peers[V].engine.snapshot(&g, &x());
    assert!(s.is_err(), "V snapshots R's write under its own epoch: {s:?}");
    // W arrives: V compacts, and M reads nothing of w through it
    w_arrives(&mut lp, g, &w_commits, &e_r);
    let s = lp.peers[V].engine.snapshot(&g, &x()).unwrap().unwrap();
    let pks = lp.sealed(V, &[s]).unwrap();
    lp.deliver_sealed(M, &pks).unwrap();
    assert!(!reads(&mut lp, M, g, "w"));
}

// spec/keys.md §17 (Passing on), notes/engine-verdicts.md (the may-write table): V holds its own
// write and R's under e_R, not established there, so it may snapshot the aspect only later and it
// waits (`Indexes::cover_waiting`) by the rule that made it wait (`snapshot::snapshot_waits`):
// a transaction touching nothing of g judges nothing of it (failed: a verdict reading only the
// thing's minting and setting let it go and took it back each transaction), and W arriving ends
// the wait.
#[test]
fn a_wait_to_snapshot_for_an_epoch_ends_with_the_epoch() {
    let (mut lp, g, w_commits, e_r, _, entry) = shape_at_v();
    lp.deliver_sealed(V, &entry).unwrap();
    put(&mut lp, V, g, "v");
    lp.peers[V].engine.core.compaction.weigh((g, x()));
    lp.peers[V].engine.compactions().unwrap();
    let waiting = |lp: &LocalPeer| lp.peers[V].engine.core.ix.cover_waiting.contains(&(g, x()));
    assert!(waiting(&lp), "V waits to snapshot g's x for e_R");
    let me = lp.peers[V].engine.tid();
    osis_base::costs::take();
    let mut m = Mutation::new();
    let u = lp.peers[V].engine.new_thing(&mut m, me);
    m.set(u, &x(), &Value::Int(1)).unwrap();
    lp.peers[V].commit(m).unwrap();
    let judged: u64 = osis_base::costs::take().iter().filter(|c| c.0 == "may write: judged").map(|c| c.2).sum();
    assert_eq!(judged, 0, "a write elsewhere judges no wait");
    assert!(waiting(&lp), "still waiting for e_R");
    w_arrives(&mut lp, g, &w_commits, &e_r);
    assert!(!waiting(&lp), "e_R established ends the wait");
}

// spec/validity.md §1.4, a removal voided by its author's concurrent lowering,
// spec/keys.md §17 (Passing on): A lowered a2 (D) before W, so wherever D is held W applies
// nothing and M reads on; e_R's names are met nowhere D is. V, holding D and e_R's box, reads R's
// write but neither seals it nor snapshots it under its own epoch, which M holds: in a world where
// an unseen re-grant of a2 makes W apply, M was removed. Also when V had established e_R and
// opened the write before D arrived (establishment is judged when V encrypts, not when it read).
#[test]
fn withdrawn_epoch_content_never_resealed() {
    for d_first in [true, false] {
        let (mut lp, g, _, e_r, w, entry) = shape(true);
        let not_w = BTreeSet::from([w]);
        if d_first {
            lp.sync(A, V).unwrap();
            send_skipping(&mut lp, R, V, &not_w);
        } else {
            send_skipping(&mut lp, R, V, &not_w);
            assert!(lp.peers[V].engine.epochs(&g).unwrap().read.is_established(&e_r), "e_R established at V before D");
        }
        lp.deliver_sealed(V, &entry).unwrap();
        if !d_first {
            lp.sync(A, V).unwrap();
        }
        assert!(lp.peers[V].engine.core.role_now(&lp.peers[M].engine.tid(), &g).is_some(), "M reads on at V");
        assert!(!lp.peers[V].engine.epochs(&g).unwrap().read.is_established(&e_r), "e_R unmet at V");
        assert!(reads(&mut lp, V, g, "w"), "V reads w by e_R's box");
        let (_, leak) = v_reseals_to_m(&mut lp, g, w);
        assert!(!leak, "d_first {d_first}: M reads R's write through V's fresh encryption");
        assert!(lp.peers[V].engine.snapshot(&g, &x()).is_err(), "d_first {d_first}: V snapshots R's write");
    }
}

/// M's forgery of a blob of commit `w`: its header, one section under M's newest read secret of
/// `g` (an epoch V holds established) carrying the delta of commit `junk` in place of w's.
fn forged(lp: &mut LocalPeer, g: Tid, w: CommitId, junk: CommitId) -> crate::per_unit::Sealed {
    let c = osis_commit::CommitBlob::decode(&lp.peers[R].engine.commit_bytes(&w).unwrap().unwrap()).unwrap();
    let j = osis_commit::CommitBlob::decode(&lp.peers[A].engine.commit_bytes(&junk).unwrap().unwrap()).unwrap();
    let ai = c.header.aspect_index(&g, "x:m.0").unwrap();
    let part = osis_commit::Part { ai, delta: j.parts.iter().find(|p| j.header.aspects[p.ai].ak.as_str() == "x:m.0").unwrap().delta.clone() };
    let secret = lp.peers[M].engine.epochs(&g).unwrap().read.newest_held().unwrap().1.clone();
    let mut rng = osis_crypto::SeededRng::from_u64(3);
    let sec = osis_commit::Section::seal(&w, &[part], None, Vec::new(), &secret, &mut rng).unwrap();
    let env = osis_commit::Envelope { header: c.header.clone(), sigs: c.sigs.clone(), sections: vec![sec] };
    crate::per_unit::frame_envelope(&env, &c.header, osis_blob::Class::Durable, &mut rng, &c).unwrap()
}

// spec/keys.md §17 (Passing on: a section counts only for the delta it carried): M, holding an
// epoch V holds established, forges a blob of R's write whose section opens under it at V, before
// R's entry reaches V. The opening carries no genuine delta of the write, so V still never seals
// it under its own epoch.
#[test]
fn forged_section_unlocks_no_reseal() {
    let (mut lp, g, w_commits, _, w, entry) = shape(false);
    let junk = put(&mut lp, A, g, "junk");
    send_skipping(&mut lp, R, V, &w_commits.iter().copied().chain([w]).collect());
    let f = forged(&mut lp, g, w, junk);
    let o = lp.peers[V].engine.open_commit(&f.blob, &f.key).unwrap();
    assert!(!o.commit.parts.is_empty(), "the forged section opens at V");
    lp.deliver_sealed(V, &entry).unwrap();
    assert!(reads(&mut lp, V, g, "w"));
    let (sealed, leak) = v_reseals_to_m(&mut lp, g, w);
    assert!(!leak, "M reads R's write through V's fresh encryption");
    assert!(!sealed);
    assert!(lp.peers[V].engine.snapshot(&g, &x()).is_err(), "V snapshots R's write");
}

/// Whether M opens a blob V made of `w` (`sealed`, as a unit entry: its header, and a copy's
/// content), wrapped for `g` under what `Engine::wrap_secret` gives V, if anything.
fn m_opens(lp: &mut LocalPeer, g: Tid, w: CommitId, sealed: &crate::per_unit::Sealed, parts: &[usize]) -> bool {
    let Some(s) = lp.peers[V].engine.wrap_secret(&g, Some((&w, parts))).unwrap() else { return false };
    let wrap = osis_crypto::wrap(&s, &sealed.id, &sealed.key, 1).unwrap();
    let m = &mut lp.peers[M].engine;
    let Some(key) = osis_blob::unwrap_any(m.opening_secrets_of(&g).iter(), &sealed.id, &wrap).map(|x| x.1) else { return false };
    m.open_commit(&sealed.blob, &key).is_ok()
}

// spec/keys.md §17 (Passing on: wraps too): V, lacking W, makes a fresh encryption of R's write
// from R's own section (verbatim) and a per-unit copy of it. The wrap gates the header (and all
// of a copy): V wraps neither under its epoch, so M opens neither, not even the header.
#[test]
fn wrap_of_others_write_withheld() {
    let (mut lp, g, w_commits, e_r, w, entry) = shape_at_v();
    lp.deliver_sealed(V, &entry).unwrap();
    let e = &entry.iter().find(|p| p.id == w).unwrap().entries[0];
    let v = &mut lp.peers[V].engine;
    let key = e.wraps.iter().find_map(|(a, wr)| osis_blob::unwrap_any(v.opening_secrets_of(a).iter(), &e.id, wr).map(|x| x.1)).unwrap();
    let sections = v.open_commit(&e.blob, &key).unwrap().sections;
    let body = v.bodies(&w).unwrap().remove(0);
    let mut rng = osis_crypto::SeededRng::from_u64(9);
    let fresh = v.seal(&body, osis_blob::Class::Durable, &sections, &mut rng).unwrap().unwrap();
    let copy = v.seal_to(&body, osis_blob::Class::Durable, &mut rng).unwrap().unwrap();
    assert!(!m_opens(&mut lp, g, w, &fresh, &body.parts), "M opens the header of V's fresh encryption");
    assert!(!m_opens(&mut lp, g, w, &copy, &body.parts), "M opens V's copy");
    // W arrives: V wraps both, and M still opens neither (V's epoch is e_R now)
    w_arrives(&mut lp, g, &w_commits, &e_r);
    assert!(lp.peers[V].engine.wrap_secret(&g, Some((&w, &body.parts))).unwrap().is_some(), "V wraps once e_R is established");
    assert!(!m_opens(&mut lp, g, w, &fresh, &body.parts) && !m_opens(&mut lp, g, w, &copy, &body.parts));
}

// spec/keys.md §17 (Passing on): R's write reaches V first by the harness's plain delivery
// (noted under e_R, the newest epoch V holds), then V opens R's entry of it under e_R, not
// established at V. The opening of a commit already held counts: V neither seals the write
// under its own (M's) epoch nor wraps a copy of it so. Once W arrives it does, also after a
// restart (the openings were written with the entry's ingest).
#[test]
fn opened_after_plain_arrival_counts() {
    let (mut lp, g, w_commits, e_r, w, entry) = shape(false);
    send_skipping(&mut lp, R, V, &w_commits);
    assert!(reads(&mut lp, V, g, "w"), "V holds w, plainly delivered");
    lp.deliver_sealed(V, &entry).unwrap();
    assert!(!lp.peers[V].engine.epochs(&g).unwrap().read.is_established(&e_r));
    let body = lp.peers[V].engine.bodies(&w).unwrap().remove(0);
    let copy = lp.peers[V].engine.seal_to(&body, osis_blob::Class::Durable, &mut osis_crypto::SeededRng::from_u64(4)).unwrap().unwrap();
    assert!(!m_opens(&mut lp, g, w, &copy, &body.parts), "M opens V's copy of w");
    let (sealed, leak) = v_reseals_to_m(&mut lp, g, w);
    assert!(!leak, "M reads R's write through V's fresh encryption");
    assert!(!sealed, "V seals w it opened only under e_R, not established");
    w_arrives(&mut lp, g, &w_commits, &e_r);
    lp.peers[V].restart(11).unwrap();
    let (sealed, leak) = v_reseals_to_m(&mut lp, g, w);
    assert!(sealed && !leak, "V seals w once it opened it under e_R, established: sealed {sealed}");
}

// spec/keys.md §17 (Passing on: the wrap gates the header): V opened R's write only under e_R,
// not established at V. A blob of it carrying no part (a header-only blob, a lasting header)
// is wrapped under no epoch of V's choosing either, so M opens not even its header.
#[test]
fn header_only_wrap_withheld() {
    let (mut lp, g, w_commits, e_r, w, entry) = shape_at_v();
    lp.deliver_sealed(V, &entry).unwrap();
    let body = lp.peers[V].engine.bodies(&w).unwrap().remove(0);
    let copy = lp.peers[V].engine.seal_to(&body, osis_blob::Class::Durable, &mut osis_crypto::SeededRng::from_u64(4)).unwrap().unwrap();
    assert!(!m_opens(&mut lp, g, w, &copy, &[]), "M opens a blob of w V wrapped as carrying no part");
    w_arrives(&mut lp, g, &w_commits, &e_r);
    assert!(lp.peers[V].engine.wrap_secret(&g, Some((&w, &[]))).unwrap().is_some(), "V wraps w's header once e_R is established");
}

// spec/keys.md §17 (Passing on): R's write w2, stamped past V's drift window, opened by V from
// R's entry under e_R (not established at V) waits pending; V restarts before it applies. Its
// openings were written with the pending copy, so once it applies V still seals it under no
// epoch of its own choosing.
#[test]
fn openings_of_a_pending_write_survive_a_restart() {
    let (mut lp, g, _, e_r, _, _) = shape_at_v();
    lp.peers[R].clock.advance(2 * osis_base::format::MAX_DRIFT_MS);
    let w2 = put(&mut lp, R, g, "w2");
    let entry = lp.sealed(R, &[w2]).unwrap();
    lp.deliver_sealed(V, &entry).unwrap();
    assert!(lp.peers[V].engine.core.ix.pending.contains_key(&w2), "w2 waits for V's clock");
    lp.peers[V].restart(13).unwrap();
    lp.peers[V].clock.advance(2 * osis_base::format::MAX_DRIFT_MS);
    lp.peers[V].tick().unwrap();
    assert!(reads(&mut lp, V, g, "w2"), "w2 applies at V");
    assert!(!lp.peers[V].engine.epochs(&g).unwrap().read.is_established(&e_r));
    let pks = lp.sealed(V, &[w2]).unwrap();
    assert!(!pks.iter().any(|p| p.id == w2), "V seals w2 it opened only under e_R");
    lp.deliver_sealed(M, &pks).unwrap();
    assert!(!reads(&mut lp, M, g, "w2"), "M reads R's write through V's fresh encryption");
}

// The sync facade's paths (`Engine::seal_body`, `rewrap`, `open_entry`): every fresh encryption
// and wrap of a body goes through `Engine::seal` and `wrap_secret`.

/// g's unit and R's entry of `w` (`entry`) under it, as the sync store holds it.
fn r_held(g: Tid, w: CommitId, entry: &[SealedPackage]) -> (Tid, HeldBlob) {
    let s = g;
    let e = &entry.iter().find(|p| p.id == w).unwrap().entries[0];
    let wrap = e.wraps.iter().find(|(a, _)| *a == g).unwrap().1;
    (s, HeldBlob { unit: crate::sync::Unit::thing(s), wrap, bytes: e.blob.clone() })
}

/// V takes R's entry through the facade (`open_entry`, as sync takes an entry it pulled).
fn v_takes(lp: &mut LocalPeer, s: &Tid, w: CommitId, h: &HeldBlob) {
    let id = osis_blob::blob_id(&h.bytes);
    let o = lp.peers[V].engine.open_entry(&crate::sync::Unit::thing(*s), &id, &h.wrap, &h.bytes, &[]).unwrap();
    assert!(matches!(o, crate::sync::Opened::Commit(c, _) if c == w), "V opens R's entry: {o:?}");
}

/// Whether M opens an entry V logs under g's unit (blob `id`, `bytes`, `wrap`): the wrap
/// under a read secret M holds (it reads the header), and whether a part of it opens too.
fn m_opens_entry(lp: &mut LocalPeer, g: Tid, w: CommitId, id: &BlobId, bytes: &[u8], wrap: &crate::sync::Wrap) -> (bool, bool) {
    let m = &mut lp.peers[M].engine;
    let Some((_, key)) = osis_blob::unwrap_any(m.opening_secrets_of(&g).iter(), id, wrap) else { return (false, false) };
    let content = m.open_commit(bytes, &key).is_ok_and(|o| !o.commit.parts.is_empty());
    m.openings_done(&w);
    (true, content)
}

/// W reaches V: e_R is established there.
fn w_arrives(lp: &mut LocalPeer, g: Tid, w_commits: &BTreeSet<CommitId>, e_r: &osis_crypto::Epoch) {
    for pk in lp.packages_for(A2, V).unwrap().into_iter().filter(|p| w_commits.contains(&p.id)) {
        let _ = lp.deliver(V, &pk);
    }
    assert!(lp.peers[V].engine.epochs(&g).unwrap().read.is_established(e_r));
}

// spec/keys.md §17 (Passing on), spec/sync-judgement.md §1, §5 (a fresh encryption: logging
// again, a deposit, a body with no held encryption): V takes R's entry of w through the facade,
// lacking W. Its fresh encryption of w (`seal_body`, with R's entry as the held blob or with none)
// is refused, so nothing of w goes under V's newest current epoch, which M holds. Once W arrives
// V seals it, and M still opens nothing of it.
#[test]
fn facade_fresh_encryption_withheld_without_the_removal() {
    let (mut lp, g, w_commits, e_r, w, entry) = shape_at_v();
    let (s, held) = r_held(g, w, &entry);
    v_takes(&mut lp, &s, w, &held);
    assert!(reads(&mut lp, V, g, "w"));
    assert!(!lp.peers[V].engine.epochs(&g).unwrap().read.is_established(&e_r));
    let mut rng = osis_crypto::SeededRng::from_u64(21);
    for given in [Vec::new(), vec![held.clone()]] {
        if let Some((sealed, wrap)) = lp.peers[V].engine.seal_body(&crate::sync::Unit::thing(s), &crate::sync::BodyId::unit(w, None), &given, &mut rng).unwrap() {
            let (header, content) = m_opens_entry(&mut lp, g, w, &sealed.id, &sealed.blob, &wrap);
            panic!("V sealed w lacking W (held blobs given: {}): M opens its header {header}, content {content}", given.len());
        }
    }
    w_arrives(&mut lp, g, &w_commits, &e_r);
    let (sealed, wrap) = lp.peers[V].engine.seal_body(&crate::sync::Unit::thing(s), &crate::sync::BodyId::unit(w, None), &[held], &mut rng).unwrap().expect("V seals w once e_R is established");
    assert_eq!(m_opens_entry(&mut lp, g, w, &sealed.id, &sealed.blob, &wrap), (false, false), "M opens V's fresh encryption of w");
}

// spec/keys.md §17 (Passing on: the wrap of a blob carrying the part), spec/sync-judgement.md
// §4 (Own store: a held blob verbatim under a wrap for S): V, lacking W, wraps R's held entry of
// w for no unit (`rewrap`); once W arrives it does, under an epoch M lacks.
#[test]
fn facade_verbatim_wrap_withheld_without_the_removal() {
    let (mut lp, g, w_commits, e_r, w, entry) = shape_at_v();
    let (s, held) = r_held(g, w, &entry);
    v_takes(&mut lp, &s, w, &held);
    let id = osis_blob::blob_id(&held.bytes);
    if let Some(wrap) = lp.peers[V].engine.rewrap(&crate::sync::BodyId::unit(w, None), &id, &crate::sync::Unit::thing(s), &held.wrap, &crate::sync::Unit::thing(s)).unwrap() {
        let (header, content) = m_opens_entry(&mut lp, g, w, &id, &held.bytes, &wrap);
        panic!("V wrapped R's entry lacking W: M opens its header {header}, content {content}");
    }
    w_arrives(&mut lp, g, &w_commits, &e_r);
    let wrap = lp.peers[V].engine.rewrap(&crate::sync::BodyId::unit(w, None), &id, &crate::sync::Unit::thing(s), &held.wrap, &crate::sync::Unit::thing(s)).unwrap().expect("V wraps R's entry once e_R is established");
    assert_eq!(m_opens_entry(&mut lp, g, w, &id, &held.bytes, &wrap), (false, false));
}

// spec/keys.md §17 (Passing on: the wrap gates the header): R logs a header-only blob of w
// (a lasting header) under e_R; V, lacking W, takes it through the facade and never opens a
// section of w. The epoch its wrap opened under counts as an opening of the header
// (`note_unwrapped`), so V wraps the header for no unit, under no epoch of its choosing,
// until W arrives; then M still opens nothing.
#[test]
fn facade_header_only_wrap_withheld_without_the_removal() {
    let (mut lp, g, w_commits, e_r, w, _) = shape_at_v();
    let r = &mut lp.peers[R].engine;
    let mut body = r.bodies(&w).unwrap().remove(0);
    body.parts.clear();
    let hdr = r.seal_to(&body, osis_blob::Class::Durable, &mut osis_crypto::SeededRng::from_u64(22)).unwrap().unwrap();
    let k = r.wrap_secret(&g, Some((&w, &[]))).unwrap().expect("R wraps its own");
    let held = HeldBlob { unit: crate::sync::Unit::thing(g), wrap: osis_crypto::wrap(&k, &hdr.id, &hdr.key, 1).unwrap(), bytes: hdr.blob.clone() };
    let s = held.unit.tid;
    v_takes(&mut lp, &s, w, &held);
    assert!(!reads(&mut lp, V, g, "w"), "V holds w's header alone");
    assert!(lp.peers[V].engine.wrap_secret(&g, Some((&w, &[]))).unwrap().is_none(), "V wraps w's header lacking W");
    if let Some(wrap) = lp.peers[V].engine.rewrap(&crate::sync::BodyId::unit(w, None), &hdr.id, &crate::sync::Unit::thing(s), &held.wrap, &crate::sync::Unit::thing(s)).unwrap() {
        let (header, _) = m_opens_entry(&mut lp, g, w, &hdr.id, &hdr.blob, &wrap);
        panic!("V wrapped w's header-only blob lacking W: M opens it {header}");
    }
    // after a restart too: the opening was written with the blob's ingest
    lp.peers[V].restart(23).unwrap();
    assert!(lp.peers[V].engine.wrap_secret(&g, Some((&w, &[]))).unwrap().is_none(), "the header opening lasts a restart");
    w_arrives(&mut lp, g, &w_commits, &e_r);
    let wrap = lp.peers[V].engine.rewrap(&crate::sync::BodyId::unit(w, None), &hdr.id, &crate::sync::Unit::thing(s), &held.wrap, &crate::sync::Unit::thing(s)).unwrap().expect("V wraps the header once e_R is established");
    assert_eq!(m_opens_entry(&mut lp, g, w, &hdr.id, &hdr.blob, &wrap), (false, false));
}

/// R's per-unit copy of its write `w` (one section under its blob key) wrapped under its epoch of
/// `under`, as `unit_tid` holds it.
fn r_copy(lp: &mut LocalPeer, under: Tid, unit_tid: Tid, w: CommitId, seed: u64) -> HeldBlob {
    let r = &mut lp.peers[R].engine;
    let body = r.bodies(&w).unwrap().remove(0);
    let copy = r.seal_to(&body, osis_blob::Class::Durable, &mut osis_crypto::SeededRng::from_u64(seed)).unwrap().unwrap();
    let k = r.wrap_secret(&under, Some((&w, &body.parts))).unwrap().expect("R wraps its own");
    HeldBlob { unit: crate::sync::Unit::thing(unit_tid), wrap: osis_crypto::wrap(&k, &copy.id, &copy.key, 1).unwrap(), bytes: copy.blob.clone() }
}

// spec/keys.md §17 (Passing on: the wrap gates the header, and all of a copy, whose content came under its wrap's epoch):
// R logs w as a per-unit copy wrapped under e_R; V, lacking W, reads w's content from it in no
// section of a read epoch. The copy's wrap epoch is an opening of the header, so V's fresh
// encryption of w is wrapped for no unit, and V's snapshot of the aspect waits, until W
// arrives; then M opens nothing of either.
#[test]
fn facade_copy_read_content_withheld_without_the_removal() {
    let (mut lp, g, w_commits, e_r, w, _) = shape_at_v();
    let s = g;
    let held = r_copy(&mut lp, g, s, w, 24);
    v_takes(&mut lp, &s, w, &held);
    assert!(reads(&mut lp, V, g, "w"), "V reads w from R's copy");
    let mut rng = osis_crypto::SeededRng::from_u64(25);
    if let Some((sealed, wrap)) = lp.peers[V].engine.seal_body(&crate::sync::Unit::thing(s), &crate::sync::BodyId::unit(w, None), std::slice::from_ref(&held), &mut rng).unwrap() {
        let (header, content) = m_opens_entry(&mut lp, g, w, &sealed.id, &sealed.blob, &wrap);
        panic!("V sealed w read from a copy lacking W: M opens its header {header}, content {content}");
    }
    assert!(lp.peers[V].engine.snapshot(&g, &x()).is_err(), "V snapshots w read from a copy under e_R, not established");
    w_arrives(&mut lp, g, &w_commits, &e_r);
    let (sealed, wrap) = lp.peers[V].engine.seal_body(&crate::sync::Unit::thing(s), &crate::sync::BodyId::unit(w, None), &[held], &mut rng).unwrap().expect("V seals w once e_R is established");
    assert_eq!(m_opens_entry(&mut lp, g, w, &sealed.id, &sealed.blob, &wrap), (false, false));
    let c = lp.peers[V].engine.snapshot(&g, &x()).unwrap().unwrap();
    let pks = lp.sealed(V, &[c]).unwrap();
    lp.deliver_sealed(M, &pks).unwrap();
    assert!(!reads(&mut lp, M, g, "w"), "M reads w through V's snapshot");
}

// spec/keys.md §17 (Passing on: a copy's content came under its wrap's epoch alone): R's write
// w reaches V first as a per-unit copy under h's unit (another thing R and V read, M does
// not, which reads g), so V reads it in no section of g. That opening counts for no epoch of g: V neither seals
// w for g's unit nor snapshots it under its own epoch of g, which M holds; not even once W
// arrives. Once V opens R's entry of w under e_R, established, it does, and M reads nothing.
#[test]
fn cross_thing_copy_content_never_resealed() {
    let (mut lp, g, w_commits, e_r, w, entry) = shape(false);
    let h = super::tests::sealable_actor(&mut lp, R);
    let v_tid = lp.peers[V].engine.tid();
    lp.peers[R].engine.grant(&h, &v_tid, &grant(Role::Admin)).unwrap();
    // h reads g, so h's unit may carry w as a copy (spec/keys.md §15 Copies: a copy of
    // content its thing may not read is not taken)
    lp.peers[R].engine.grant(&g, &h, &grant(Role::Read)).unwrap();
    send_skipping(&mut lp, R, V, &w_commits.iter().copied().chain([w]).collect());
    // V takes R's grant on h by its fire
    lp.tell_unless_held(V).unwrap();
    let sh = h;
    let copied = r_copy(&mut lp, h, sh, w, 26);
    v_takes(&mut lp, &sh, w, &copied);
    assert!(reads(&mut lp, V, g, "w"), "V reads w from the copy");
    let s = g;
    let mut rng = osis_crypto::SeededRng::from_u64(27);
    for arrived in [false, true] {
        if arrived {
            w_arrives(&mut lp, g, &w_commits, &e_r);
        }
        if let Some((sealed, wrap)) = lp.peers[V].engine.seal_body(&crate::sync::Unit::thing(s), &crate::sync::BodyId::unit(w, None), std::slice::from_ref(&copied), &mut rng).unwrap() {
            let (header, content) = m_opens_entry(&mut lp, g, w, &sealed.id, &sealed.blob, &wrap);
            panic!("W arrived {arrived}: V sealed w read from h's copy: M opens its header {header}, content {content}");
        }
        assert!(lp.peers[V].engine.snapshot(&g, &x()).is_err(), "W arrived {arrived}: V snapshots w read from h's copy");
    }
    let (_, held) = r_held(g, w, &entry);
    v_takes(&mut lp, &s, w, &held);
    let (sealed, wrap) = lp.peers[V].engine.seal_body(&crate::sync::Unit::thing(s), &crate::sync::BodyId::unit(w, None), &[copied, held], &mut rng).unwrap().expect("V seals w once it opened R's section under e_R, established");
    assert_eq!(m_opens_entry(&mut lp, g, w, &sealed.id, &sealed.blob, &wrap), (false, false));
    let c = lp.peers[V].engine.snapshot(&g, &x()).unwrap().unwrap();
    let pks = lp.sealed(V, &[c]).unwrap();
    lp.deliver_sealed(M, &pks).unwrap();
    assert!(!reads(&mut lp, M, g, "w"), "M reads w through V's snapshot");
}

// spec/keys.md §17 (Passing on), spec/sync-judgement.md §1, §5: A, not knowing W, writes w0
// under e0 (an epoch M holds, established at V); V opened A's entry of it under e0 and holds
// e_R, not established. V's fresh encryption of w0 is made (A's section verbatim when given,
// else sealed: e0 is established at V), and M reads w0 through it as it read A's own entry.
#[test]
fn old_epoch_section_sealed_while_newest_unestablished() {
    let (mut lp, g, _, e_r, _, _) = shape_at_v();
    assert!(!lp.peers[V].engine.epochs(&g).unwrap().read.is_established(&e_r));
    let w0 = put(&mut lp, A, g, "w0");
    let entry = lp.sealed(A, &[w0]).unwrap();
    let s = g;
    let e = &entry.iter().find(|p| p.id == w0).unwrap().entries[0];
    let held = HeldBlob { unit: crate::sync::Unit::thing(s), wrap: e.wraps.iter().find(|(a, _)| *a == g).unwrap().1, bytes: e.blob.clone() };
    v_takes(&mut lp, &s, w0, &held);
    assert_eq!(m_opens_entry(&mut lp, g, w0, &e.id, &e.blob, &held.wrap), (true, true), "M reads A's entry of w0");
    let mut rng = osis_crypto::SeededRng::from_u64(29);
    for given in [vec![held.clone()], Vec::new()] {
        let (sealed, wrap) = lp.peers[V].engine.seal_body(&crate::sync::Unit::thing(s), &crate::sync::BodyId::unit(w0, None), &given, &mut rng).unwrap().expect("V seals w0, opened under e0, established");
        assert!(!lp.peers[V].engine.open_commit(&sealed.blob, &sealed.key).unwrap().commit.parts.is_empty(), "V opens its fresh encryption");
        let (_, content) = m_opens_entry(&mut lp, g, w0, &sealed.id, &sealed.blob, &wrap);
        assert!(content, "given {}: M reads V's encryption of w0 as it reads A's", given.len());
    }
}

// spec/keys.md §17 (Passing on: the wrap gates the header; core/test/tla/forks/ForkPass.tla):
// A's write w0, under e0, reaches V only as A's blob wrapped again by R under e_R, which V holds
// but has not established. V's only unwrap of w0 is under e_R, but it opened w0's genuine
// section under e0, established: the header goes with that section to e0's holders, so V wraps
// w0 under its own epoch and M reads it, as it reads A's own entry.
#[test]
fn header_passes_by_a_section_under_an_established_epoch() {
    let (mut lp, g, _, e_r, _, _) = shape_at_v();
    let w0 = put(&mut lp, A, g, "w0");
    let entry = lp.sealed(A, &[w0]).unwrap();
    let e = &entry.iter().find(|p| p.id == w0).unwrap().entries[0];
    let a_wrap = e.wraps.iter().find(|(a, _)| *a == g).unwrap().1;
    lp.deliver_sealed(R, &entry).unwrap();
    let r = &mut lp.peers[R].engine;
    let (_, key) = osis_blob::unwrap_any(r.opening_secrets_of(&g).iter(), &e.id, &a_wrap).expect("R opens A's entry");
    let parts = r.bodies(&w0).unwrap().remove(0).parts;
    let k = r.wrap_secret(&g, Some((&w0, &parts))).unwrap().expect("R wraps w0 under e_R");
    let held = HeldBlob { unit: crate::sync::Unit::thing(g), wrap: osis_crypto::wrap(&k, &e.id, &key, 1).unwrap(), bytes: e.blob.clone() };
    assert!(osis_blob::unwrap_any(lp.peers[M].engine.opening_secrets_of(&g).iter(), &e.id, &held.wrap).is_none(), "R's wrap is under e_R, which M lacks");
    v_takes(&mut lp, &g, w0, &held);
    assert!(!lp.peers[V].engine.epochs(&g).unwrap().read.is_established(&e_r));
    assert!(reads(&mut lp, V, g, "w0"));
    let wrap = lp.peers[V].engine.rewrap(&crate::sync::BodyId::unit(w0, None), &e.id, &held.unit, &held.wrap, &held.unit).unwrap().expect("V wraps w0 again under its own epoch");
    assert_eq!(m_opens_entry(&mut lp, g, w0, &e.id, &e.blob, &wrap), (true, true), "M reads w0 through V's wrap");
}

// spec/keys.md §17 (Passing on: the wrap gates the header, judged per wrap; core/test/tla/forks/
// ForkPass.tla, two things): R writes c on g and on h (R and V read h, M does not). Its blob
// carrying h's part alone reaches V wrapped under e_h (established at V) and under e_R (not):
// V holds no content of c's part on g, so only the header clause binds a wrap of it under g. The
// opening under e_h says the header reached h's holders, not g's: V wraps c under none of its
// epochs of g (M holds V's newest established one) until W arrives and e_R is established.
#[test]
fn header_passes_under_a_thing_only_by_an_opening_on_it() {
    let (mut lp, g, w_commits, e_r, _, _) = shape_at_v();
    let h = super::tests::target_thing(&mut lp, R);
    let v_tid = lp.peers[V].engine.tid();
    lp.peers[R].engine.grant(&h, &v_tid, &grant(Role::Read)).unwrap();
    send_skipping(&mut lp, R, V, &w_commits);
    assert!(lp.peers[M].engine.epochs(&h).is_none_or(|e| e.read.newest_held().is_none()), "M holds no read secret of h");
    lp.advance(7);
    let mut m = Mutation::new();
    for t in [g, h] {
        m.op(t, &x(), PathOp { path: vec![PathSeg::Key(Value::Str("c".into()))], op: Op::Put(Value::Int(1)) }).unwrap();
    }
    let c = lp.peers[R].commit(m).unwrap().unwrap();
    // R's blob of c holding h's part alone, wrapped under h's unit and g's
    let r = &mut lp.peers[R].engine;
    let full = osis_commit::CommitBlob::decode(&r.commit_bytes(&c).unwrap().unwrap()).unwrap();
    let on_h = osis_commit::rewrite(&full, |ai| full.header.aspects[ai].tid != h);
    let parts: Vec<usize> = on_h.parts.iter().map(|p| p.ai).collect();
    let mut body = r.bodies(&c).unwrap().remove(0);
    (body.parts, body.plaintext) = (parts.clone(), on_h.encode());
    let mut rng = osis_crypto::SeededRng::from_u64(37);
    let b = r.seal(&body, osis_blob::Class::Durable, &[], &mut rng).unwrap().unwrap();
    let wrap_of = |r: &mut crate::Engine, t: &Tid| osis_crypto::wrap(&r.wrap_secret(t, Some((&c, &parts))).unwrap().unwrap(), &b.id, &b.key, 1).unwrap();
    let (wh, wg) = (wrap_of(r, &h), wrap_of(r, &g));
    for (t, w) in [(h, wh), (g, wg)] {
        let o = lp.peers[V].engine.open_entry(&crate::sync::Unit::thing(t), &b.id, &w, &b.blob, &[]).unwrap();
        assert!(matches!(o, crate::sync::Opened::Commit(x, _) if x == c), "V opens R's blob under {t:?}'s unit: {o:?}");
    }
    assert!(reads(&mut lp, V, h, "c") && !reads(&mut lp, V, g, "c"), "V holds c's part on h, not on g");
    let v = &mut lp.peers[V].engine;
    if let Some(k) = v.wrap_secret(&g, Some((&c, &parts))).unwrap() {
        let wrap = osis_crypto::wrap(&k, &b.id, &b.key, 1).unwrap();
        let (header, _) = m_opens_entry(&mut lp, g, c, &b.id, &b.blob, &wrap);
        panic!("V wraps c under g lacking W: M opens its header {header}");
    }
    w_arrives(&mut lp, g, &w_commits, &e_r);
    let k = lp.peers[V].engine.wrap_secret(&g, Some((&c, &parts))).unwrap().expect("V wraps c under g once e_R is established");
    let wrap = osis_crypto::wrap(&k, &b.id, &b.key, 1).unwrap();
    assert_eq!(m_opens_entry(&mut lp, g, c, &b.id, &b.blob, &wrap), (false, false), "M opens V's wrap of c");
}

// spec/keys.md §17 (Passing on: an opening counts only under an epoch established here, and
// only for the delta it carried): M forges a copy of R's write w (its header, junk delta, one
// section under the blob key) wrapped under M's newest epoch of g, established at V. V takes it
// through the facade before R's entry: the forged copy's opening carries no genuine delta of w,
// so V still neither seals w for g's unit nor snapshots it under its own epoch.
#[test]
fn planted_copy_unlocks_no_reseal() {
    let (mut lp, g, w_commits, _, w, entry) = shape(false);
    let junk = put(&mut lp, A, g, "junk");
    send_skipping(&mut lp, R, V, &w_commits.iter().copied().chain([w]).collect());
    let c = osis_commit::CommitBlob::decode(&lp.peers[R].engine.commit_bytes(&w).unwrap().unwrap()).unwrap();
    let j = osis_commit::CommitBlob::decode(&lp.peers[A].engine.commit_bytes(&junk).unwrap().unwrap()).unwrap();
    let ai = c.header.aspect_index(&g, "x:m.0").unwrap();
    let part = osis_commit::Part { ai, delta: j.parts.iter().find(|p| j.header.aspects[p.ai].ak.as_str() == "x:m.0").unwrap().delta.clone() };
    let mut rng = osis_crypto::SeededRng::from_u64(31);
    let key = osis_crypto::Secret32::random(&mut rng);
    let sec = osis_commit::Section::seal(&w, &[part], None, Vec::new(), &key, &mut rng).unwrap();
    let env = osis_commit::Envelope { header: c.header.clone(), sigs: c.sigs.clone(), sections: vec![sec] };
    let f = crate::per_unit::frame_envelope(&env, &c.header, osis_blob::Class::Durable, &mut rng, &c).unwrap();
    let mk = lp.peers[M].engine.epochs(&g).unwrap().read.newest_held().unwrap().1.clone();
    let s = g;
    let planted = HeldBlob { unit: crate::sync::Unit::thing(s), wrap: osis_crypto::wrap(&mk, &f.id, &f.key, 1).unwrap(), bytes: f.blob.clone() };
    let o = lp.peers[V].engine.open_entry(&crate::sync::Unit::thing(s), &f.id, &planted.wrap, &planted.bytes, &[]).unwrap();
    assert!(matches!(o, crate::sync::Opened::Commit(c, _) if c == w) && !reads(&mut lp, V, g, "w"), "V takes the planted copy, its junk delta refused: {o:?}");
    let (_, held) = r_held(g, w, &entry);
    v_takes(&mut lp, &s, w, &held);
    assert!(reads(&mut lp, V, g, "w"));
    if let Some((sealed, wrap)) = lp.peers[V].engine.seal_body(&crate::sync::Unit::thing(s), &crate::sync::BodyId::unit(w, None), &[planted, held], &mut rng).unwrap() {
        let (header, content) = m_opens_entry(&mut lp, g, w, &sealed.id, &sealed.blob, &wrap);
        panic!("V sealed w after a planted copy: M opens its header {header}, content {content}");
    }
    assert!(lp.peers[V].engine.snapshot(&g, &x()).is_err(), "V snapshots w after a planted copy");
}

// spec/keys.md §17 (Passing on): R's write w2, stamped past V's drift window, reaches V as a
// copy wrapped under e_R (not established at V) and waits pending; V restarts before it applies.
// The copy's opening was written with the pending commit, so once w2 applies V still seals it
// under no epoch of its own choosing, nor snapshots it.
#[test]
fn copy_opening_of_a_pending_write_survives_a_restart() {
    let (mut lp, g, _, e_r, _, _) = shape_at_v();
    lp.peers[R].clock.advance(2 * osis_base::format::MAX_DRIFT_MS);
    let w2 = put(&mut lp, R, g, "w2");
    let s = g;
    let held = r_copy(&mut lp, g, s, w2, 32);
    let _ = lp.peers[V].engine.open_entry(&crate::sync::Unit::thing(s), &osis_blob::blob_id(&held.bytes), &held.wrap, &held.bytes, &[]).unwrap();
    assert!(lp.peers[V].engine.core.ix.pending.contains_key(&w2), "w2 waits for V's clock");
    lp.peers[V].restart(33).unwrap();
    lp.peers[V].clock.advance(2 * osis_base::format::MAX_DRIFT_MS);
    lp.peers[V].tick().unwrap();
    assert!(reads(&mut lp, V, g, "w2"), "w2 applies at V");
    assert!(!lp.peers[V].engine.epochs(&g).unwrap().read.is_established(&e_r));
    let mut rng = osis_crypto::SeededRng::from_u64(34);
    assert!(lp.peers[V].engine.seal_body(&crate::sync::Unit::thing(s), &crate::sync::BodyId::unit(w2, None), std::slice::from_ref(&held), &mut rng).unwrap().is_none(), "V seals w2 read from a copy under e_R");
    assert!(lp.peers[V].engine.snapshot(&g, &x()).is_err(), "V snapshots w2 read from a copy under e_R");
}

// spec/keys.md §17 (Granted without history: a part's floor is the greatest floor of an epoch it was
// opened under), §17 (Passing on): A writes w0, then grants N read without history.
// P (an admin, with history), holding the grant's epoch, reads w0 only from A's copy wrapped under e0: the
// copy's opening keeps e0's floor, so P's fresh encryption of w0, given the copy or A's own
// entry, goes under no epoch N opens, and N reads nothing of it.
#[test]
fn copy_read_below_a_grant_without_history_keeps_its_floor() {
    let mut lp = super::tests::synced(3);
    let tids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
    let (a, p, n) = (0, 1, 2);
    let g = super::tests::sealable_actor(&mut lp, a);
    lp.peers[a].engine.grant(&g, &tids[p], &grant(Role::Admin)).unwrap();
    lp.sync_all().unwrap();
    let w0 = put(&mut lp, a, g, "w0");
    let ra = &mut lp.peers[a].engine;
    let body = ra.bodies(&w0).unwrap().remove(0);
    let copy = ra.seal_to(&body, osis_blob::Class::Durable, &mut osis_crypto::SeededRng::from_u64(35)).unwrap().unwrap();
    let k = ra.wrap_secret(&g, Some((&w0, &body.parts))).unwrap().expect("A wraps its own");
    let entry = lp.sealed(a, &[w0]).unwrap();
    let s = g;
    let copied = HeldBlob { unit: crate::sync::Unit::thing(s), wrap: osis_crypto::wrap(&k, &copy.id, &copy.key, 1).unwrap(), bytes: copy.blob.clone() };
    lp.peers[a].engine.grant_with(&g, &tids[n], &grant(Role::Read), crate::flows::grants::History::None).unwrap();
    send_skipping(&mut lp, a, p, &BTreeSet::from([w0]));
    send_skipping(&mut lp, a, n, &BTreeSet::from([w0]));
    // P takes the copy once it holds the grant's epoch: the opening is e0's, not P's newest epoch's
    assert!(matches!(lp.peers[p].engine.open_entry(&crate::sync::Unit::thing(s), &copy.id, &copied.wrap, &copied.bytes, &[]).unwrap(), crate::sync::Opened::Commit(c, _) if c == w0));
    assert!(reads(&mut lp, p, g, "w0"), "P reads w0 from A's copy");
    let e = &entry.iter().find(|x| x.id == w0).unwrap().entries[0];
    let held = HeldBlob { unit: crate::sync::Unit::thing(s), wrap: e.wraps.iter().find(|(t, _)| *t == g).unwrap().1, bytes: e.blob.clone() };
    let mut rng = osis_crypto::SeededRng::from_u64(36);
    for given in [vec![copied.clone()], vec![copied, held]] {
        let Some((sealed, wrap)) = lp.peers[p].engine.seal_body(&crate::sync::Unit::thing(s), &crate::sync::BodyId::unit(w0, None), &given, &mut rng).unwrap() else { continue };
        let ne = &mut lp.peers[n].engine;
        let Some((_, key)) = osis_blob::unwrap_any(ne.opening_secrets_of(&g).iter(), &sealed.id, &wrap) else { continue };
        let content = ne.open_commit(&sealed.blob, &key).is_ok_and(|o| !o.commit.parts.is_empty());
        ne.openings_done(&w0);
        panic!("given {}: N opens P's fresh encryption of w0 from before its grant (content {content})", given.len());
    }
}

// spec/keys.md §17 (Passing on), spec/sync-store.md §1 (Repair): a repair writes the aspect's
// current value again under V's own epoch, so it carries state as a snapshot does and waits as one
// does. V wrote a large value; R, after removing M, edits it under e_R, reusing V's chunks. V,
// holding e_R's box but not W, repairs the reused chunks only once W makes e_R established, and M
// reads none of R's edit through the repair.
#[test]
fn relink_without_the_removal_leaks_nothing() {
    let big_ak = Ak::new("x:big.0").unwrap();
    let (mut lp, g, tids) = granted(5, &[(A2, Role::Admin), (M, Role::Read), (R, Role::Admin), (V, Role::Admin)]);
    let mut v = vec![0u8; 256 << 10];
    osis_crypto::RngCore::fill_bytes(&mut osis_crypto::SeededRng::from_u64(9), &mut v);
    let mut m = Mutation::new();
    m.set(g, &big_ak, &Value::Bytes(v.clone())).unwrap();
    lp.peers[V].commit(m).unwrap().unwrap();
    lp.sync_all().unwrap();
    lp.peers[A2].clock.advance(5_000);
    let before = commit_ids(&mut lp, A2);
    lp.peers[A2].engine.lower(&g, &Lowering { holder: tids[M], new: None, retain: None }).unwrap();
    let w_commits: BTreeSet<CommitId> = commit_ids(&mut lp, A2).difference(&before).copied().collect();
    lp.sync(A2, R).unwrap();
    lp.peers[R].clock.advance(10_000);
    rotate_leaving_out(&mut lp, R, g, &BTreeSet::from([Role::Read]), &[]);
    let n = v.len();
    v[n - 4..].copy_from_slice(b"by R");
    lp.advance(7);
    let mut m = Mutation::new();
    m.set(g, &big_ak, &Value::Bytes(v.clone())).unwrap();
    let w = lp.peers[R].commit(m).unwrap().unwrap();
    let entry = lp.sealed(R, &[w]).unwrap();
    send_skipping(&mut lp, R, V, &w_commits.iter().copied().chain([w]).collect());
    lp.deliver_sealed(V, &entry).unwrap();
    let read_v = |lp: &mut LocalPeer, i: usize| match lp.peers[i].engine.get(&g, &big_ak).unwrap() {
        Some(Value::Link(l)) => lp.peers[i].engine.read_large(&g, &l).ok(),
        x => x,
    };
    assert_eq!(read_v(&mut lp, V), Some(Value::Bytes(v.clone())), "V reads R's edit by e_R's box");
    let lost = lp.peers[V].engine.live_trees(&g).unwrap().blobs;
    let r = lp.peers[V].engine.relink(&lost, &[g].into()).unwrap();
    if let Some(c) = r {
        let pks = lp.sealed(V, &[c]).unwrap();
        lp.deliver_sealed(M, &pks).unwrap();
        assert_ne!(read_v(&mut lp, M), Some(Value::Bytes(v.clone())), "M reads R's edit through V's repair");
    }
    assert_eq!(r, None, "V repairs R's edit under its own epoch with e_R not established");
    // W arrives: V repairs, and M reads nothing of R's edit through it
    for pk in lp.packages_for(A2, V).unwrap().into_iter().filter(|p| w_commits.contains(&p.id)) {
        let _ = lp.deliver(V, &pk);
    }
    let c = lp.peers[V].engine.relink(&lost, &[g].into()).unwrap().expect("a repair once e_R is established");
    let pks = lp.sealed(V, &[c]).unwrap();
    lp.deliver_sealed(M, &pks).unwrap();
    assert_ne!(read_v(&mut lp, M), Some(Value::Bytes(v)), "M reads R's edit through V's repair");
}

// spec/keys.md §11 (Encrypting under): a node MUST NOT encrypt under an epoch blocked at it,
// wrapping included; one that may not rotate waits for a rotation. Admin A removes reader M; a
// writer W holding the removal but not its rotation (the removal's `secrets.0` part) holds the read epoch M holds as its newest,
// blocked: W wraps nothing of g under it, A's earlier write included, until the rotation arrives
#[test]
fn a_wrap_waits_for_a_rotation_covering_a_known_removal() {
    let (mut lp, g, tids) = granted(3, &[(1, Role::Write), (2, Role::Read)]);
    let c0 = put(&mut lp, 0, g, "before");
    lp.sync(0, 1).unwrap();
    let removal = lp.peers[0].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap().commits[0];
    super::tests::deliver_without_secrets(&mut lp, 0, 1, g);
    assert!(lp.peers[1].engine.holds_commit(&removal));
    let parts: Vec<usize> = lp.peers[1].engine.bodies(&c0).unwrap().remove(0).parts;
    assert!(lp.peers[1].engine.wrap_secret(&g, Some((&c0, &parts))).unwrap().is_none(), "W wraps under no epoch the removed reader holds");
    send_skipping(&mut lp, 0, 1, &BTreeSet::new());
    assert!(lp.peers[1].engine.wrap_secret(&g, Some((&c0, &parts))).unwrap().is_some(), "the rotation held, W wraps");
}

// spec/permissions.md §2.3 (Finalize: a node with write holding a grant past its `until` writes the
// finalize before its next commit encrypting under the target), spec/keys.md §11 (Writing): admin
// A's write after the `until` finalizes first, with the rotation, and names the new epoch, which
// the departed reader is not boxed at (failed: named the old one, the finalize left to the duties)
#[test]
fn a_write_after_a_passed_until_finalizes_first() {
    let (mut lp, g, tids) = granted(2, &[]);
    let until = osis_base::Time(lp.peers[0].engine.core.now().0 + 100);
    lp.peers[0].engine.grant(&g, &tids[1], &osis_schema::core_types::Grant { until: Some(until), ..grant(Role::Read) }).unwrap();
    lp.sync_all().unwrap();
    let old = newest_read(&lp, 0, g);
    lp.peers[0].clock.advance(1_000);
    let w = put(&mut lp, 0, g, "after");
    assert!(!lp.peers[0].engine.role_duty_due(&g).unwrap(), "the finalize is still due");
    let new = newest_read(&lp, 0, g);
    assert_ne!(new, old, "the finalize rotated read");
    let h = lp.peers[0].engine.header(&w).unwrap();
    assert_eq!(lp.peers[0].engine.core.written_under(&h, &g).map(|x| x.0), new, "the write names the old epoch");
    let parts = lp.peers[0].engine.bodies(&w).unwrap().remove(0).parts;
    assert!(lp.peers[0].engine.wrap_secret(&g, Some((&w, &parts))).unwrap().is_some(), "the write wraps");
}

// notes/engine.md (Roles at now: every role-at-now read goes through `Core::role_now`, on the
// memo clock): `acting_role` and `role_on` read a role held by a grant with an `until`; a follower
// of either is due when the clock passes it, with nothing else moving, and reads the role gone.
// So is a follower of the roster holding it (`roster`, read alone).
#[test]
fn roles_at_now_move_at_an_until() {
    let (mut lp, g, tids) = granted(2, &[]);
    let until = osis_base::Time(lp.peers[0].engine.core.now().0 + 1_000);
    lp.peers[0].engine.grant(&g, &tids[1], &osis_schema::core_types::Grant { until: Some(until), ..grant(Role::Read) }).unwrap();
    lp.sync_all().unwrap();
    let mut fx: osis_base::memo::Effects<u8, Option<Role>> = osis_base::memo::Effects::new("roles at now");
    fx.want(0);
    fx.want(1);
    let (e0, e1) = { let (a, b) = lp.peers.split_at_mut(1); (&mut a[0].engine, &mut b[0].engine) };
    assert_eq!(fx.settle(&0, || e0.core.role_now(&tids[1], &g)), Some((None, Some(Role::Read))));
    assert_eq!(fx.settle(&1, || e1.role_on(&g).unwrap()), Some((None, Some(Role::Read))));
    assert!(fx.due().is_empty());
    let mut rosters: osis_base::memo::Effects<(), Vec<Tid>> = osis_base::memo::Effects::new("roster at now");
    rosters.want(());
    assert!(rosters.settle(&(), || e1.roster(&g).into_keys().collect()).is_some_and(|(_, r)| r.contains(&tids[1])));
    lp.peers[0].clock.advance(2_000);
    lp.peers[1].clock.advance(2_000);
    for p in &mut lp.peers {
        let now = p.engine.wall();
        p.engine.set_now(now);
    }
    assert_eq!(fx.due(), vec![0, 1], "both due at the until");
    assert_eq!(rosters.due(), vec![()], "the roster too");
    assert!(rosters.settle(&(), || lp.peers[1].engine.roster(&g).into_keys().collect()).is_some_and(|(_, r)| !r.contains(&tids[1])));
    let (e0, e1) = { let (a, b) = lp.peers.split_at_mut(1); (&mut a[0].engine, &mut b[0].engine) };
    assert_eq!(fx.settle(&0, || e0.core.role_now(&tids[1], &g)), Some((Some(Some(Role::Read)), None)));
    assert_eq!(fx.settle(&1, || e1.role_on(&g).unwrap()), Some((Some(Some(Role::Read)), None)));
}

// spec/permissions.md §2.3 (Finalize), spec/sync.md §2 (Work in proportion to change): a role duty
// on g owed through a chain of holders (m1 holds g, m2 holds m1, the reader holds m2 until
// a time) falls due when the clock passes that `until`, nothing else moving: a follower of g's
// duty alone is due then.
#[test]
fn a_duty_down_a_holder_chain_is_due_at_its_until() {
    let (mut lp, g, tids) = granted(2, &[]);
    let m1 = super::tests::sealable_actor(&mut lp, 0);
    let m2 = super::tests::sealable_actor(&mut lp, 0);
    lp.grant_through(0, g, m1, &grant(Role::Read));
    lp.grant_through(0, m1, m2, &grant(Role::Read));
    let e0 = &mut lp.peers[0].engine;
    let until = osis_base::Time(e0.core.now().0 + 1_000);
    e0.grant(&m2, &tids[1], &osis_schema::core_types::Grant { until: Some(until), ..grant(Role::Read) }).unwrap();
    lp.sync_all().unwrap();
    let mut fx: osis_base::memo::Effects<(), bool> = osis_base::memo::Effects::new("duty on g");
    fx.want(());
    let e0 = &mut lp.peers[0].engine;
    assert_eq!(fx.settle(&(), || e0.role_duty_due(&g).unwrap()), Some((None, false)));
    assert!(fx.due().is_empty());
    lp.peers[0].clock.advance(2_000);
    let e0 = &mut lp.peers[0].engine;
    let now = e0.wall();
    e0.set_now(now);
    assert_eq!(fx.due(), vec![()], "due at the until");
    assert_eq!(fx.settle(&(), || e0.role_duty_due(&g).unwrap()), Some((Some(false), true)));
}

// spec/keys.md §15 (An `until` passing), spec/sync.md §2: a reader
// holding g only through a chain of holders whose far end has an `until` loses g at it: a
// follower of its lost access alone is due when the clock passes it, nothing else moving, and
// reads a loss by the `until` alone (`lost_timed`, not `lost_due`).
#[test]
fn access_down_a_holder_chain_is_lost_at_its_until() {
    let (mut lp, g, tids) = granted(2, &[]);
    let m1 = super::tests::sealable_actor(&mut lp, 0);
    let m2 = super::tests::sealable_actor(&mut lp, 0);
    lp.grant_through(0, g, m1, &grant(Role::Read));
    lp.grant_through(0, m1, m2, &grant(Role::Read));
    let e0 = &mut lp.peers[0].engine;
    let until = osis_base::Time(e0.core.now().0 + 1_000);
    e0.grant(&m2, &tids[1], &osis_schema::core_types::Grant { until: Some(until), ..grant(Role::Read) }).unwrap();
    lp.sync_all().unwrap();
    let mut fx: osis_base::memo::Effects<(), bool> = osis_base::memo::Effects::new("lost g");
    fx.want(());
    let e1 = &mut lp.peers[1].engine;
    assert!(e1.core.ix.secrets.contains_key(&g), "the reader holds g's secrets");
    assert_eq!(fx.settle(&(), || e1.lost_due(&g).unwrap()), Some((None, false)));
    assert!(fx.due().is_empty());
    lp.peers[1].clock.advance(2_000);
    let e1 = &mut lp.peers[1].engine;
    let now = e1.wall();
    e1.set_now(now);
    assert_eq!(fx.due(), vec![()], "due at the until");
    assert!(!e1.lost_due(&g).unwrap() && e1.lost_timed(&g).unwrap().is_some(), "lost by the until alone");
}


/// W (1), a writer, rotates g's read while A (0) removes it, neither seeing the other (an honest
/// race); Z (2) takes W's rotation first, so W's epoch is its newest current one, and, where
/// `write`, writes "z" under it. Returns the peers, g, the tids and W's epoch.
fn z_writes_under_ws_epoch(n: usize, write: bool) -> (LocalPeer, Tid, Vec<Tid>, osis_crypto::Epoch) {
    let (mut lp, g, tids) = granted(n, &[(1, Role::Write), (2, Role::Write)]);
    lp.advance(1_000);
    super::tests::rotate_as(&mut lp, 1, g, &BTreeSet::from([Role::Read]), &[]).unwrap();
    let e_w = newest_read(&lp, 1, g).unwrap();
    lp.sync(1, 2).unwrap();
    assert_eq!(newest_read(&lp, 2, g), Some(e_w), "Z takes W's epoch");
    lp.advance(1_000);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
    if write {
        put(&mut lp, 2, g, "z");
    }
    (lp, g, tids, e_w)
}

// spec/keys.md §9 Taken in for writes (unbacked), spec/validity.md §1.7: as
// `z_writes_under_ws_epoch`. A's removal's list does not name W's rotation, so it is invalid
// wherever the removal is held: W's epoch is unbacked, never current there, and Z's write, valid
// by its path, is taken in at A and kept at Z. Fails with unbacked epochs taking nothing in: Z's
// write is refused at Z and waits for good at A.
#[test]
fn a_write_under_a_concurrently_removed_writers_epoch_is_kept() {
    let (mut lp, g, _, e_w) = z_writes_under_ws_epoch(3, true);
    lp.sync_all().unwrap();
    lp.sync_all().unwrap();
    for i in [0, 2] {
        assert!(!lp.peers[i].engine.epochs(&g).unwrap().read.is_current(&e_w), "peer {i}: W's epoch is not current");
    }
    assert_eq!((reads(&mut lp, 0, g, "z"), reads(&mut lp, 2, g, "z")), (true, true), "A and Z read Z's write");
}

// spec/keys.md §7 History (an unbacked epoch a held write names, whatever its n), §13 History
// add: as `a_write_under_a_concurrently_removed_writers_epoch_is_kept`, A grants G (3) read with
// history after the removal, its grant's history not carrying W's epoch (A had not received Z's
// write, nor would it carry an epoch not established). At their upkeep A and Z, holding Z's write
// and W's epoch's secret, add it to the history of the current epoch (of W's epoch's own n), and G
// reads Z's write. Fails with unbacked epochs left out of history (or held to a lower n): G alone
// lacks Z's write.
#[test]
fn a_reader_granted_after_the_removal_reads_a_write_under_an_unbacked_epoch() {
    let (mut lp, g, _) = granted_after_the_removal(true);
    assert_eq!((0..4).map(|i| reads(&mut lp, i, g, "z")).collect::<Vec<_>>(), vec![true, true, true, true], "every reader reads Z's write");
}

/// `z_writes_under_ws_epoch` with four peers, A granting G (3) read with history after the
/// removal, and every peer syncing and keeping up until settled. Returns the peers, g and W's epoch.
fn granted_after_the_removal(write: bool) -> (LocalPeer, Tid, osis_crypto::Epoch) {
    let (mut lp, g, tids, e_w) = z_writes_under_ws_epoch(4, write);
    lp.peers[0].engine.grant(&g, &tids[3], &grant(Role::Read)).unwrap();
    for _ in 0..3 {
        lp.sync_all().unwrap();
        for i in 0..4 {
            lp.peers[i].engine.upkeep_after_pass(&g).unwrap();
        }
    }
    lp.sync_all().unwrap();
    (lp, g, e_w)
}

// spec/keys.md §7 History (an unbacked epoch carried only while a held write names it): as
// `a_reader_granted_after_the_removal_reads_a_write_under_an_unbacked_epoch`, but nobody writes
// under W's epoch: no history carries it, so G never holds its secret, and the removed writer's
// rotations alone grow no honest history (model `CutEpoch` `CE_carryall`). Fails with every
// unbacked epoch held carried.
#[test]
fn an_unbacked_epoch_no_write_names_is_carried_in_no_history() {
    let (lp, g, e_w) = granted_after_the_removal(false);
    assert!(lp.peers[0].engine.epochs(&g).unwrap().read.get(&e_w).is_some_and(|i| i.unbacked && i.secret.is_some()), "A holds W's epoch, unbacked, and its secret");
    assert!(lp.peers[3].engine.epochs(&g).unwrap().read.get(&e_w).is_none_or(|i| i.secret.is_none()), "G never holds W's epoch's secret");
}
