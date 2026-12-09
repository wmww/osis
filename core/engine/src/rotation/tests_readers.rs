//! Reader boxes (spec/keys.md §4 Reader boxes, §14 Re-seal, §13 Tip add): a holder left out of an
//! epoch is re-sealed by any holder of it, the thing's one writer gone; a hostile reader's boxes
//! force no rotation (the rotation TLA models (removed; git history) Depth0 D0_relay_live, D0_hostile).
//!
//! World: `g` of peer W (admin), read by R and H, peer N holding nothing on it.

#![allow(clippy::unwrap_used)]
use super::tests::{granted, newest_read, rotate_as, send_skipping, Rng};
use crate::flows::Lowering;
use crate::local_peer::LocalPeer;
use crate::Mutation;
use osis_base::{Role, Tid, Ts};
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

const W: usize = 0;
const R: usize = 1;
const H: usize = 2;
const N: usize = 3;

/// R and H read `g` (W's), N holds nothing on it; all synced.
fn world() -> (LocalPeer, Tid, Vec<Tid>) {
    granted(4, &[(R, Role::Read), (H, Role::Read)])
}

/// W rotates sync and read of `g` leaving `left` out (nothing recorded), then is gone: only
/// `to` gets the rotation. The new read epoch.
fn writer_leaves_out(lp: &mut LocalPeer, g: Tid, left: Tid, to: &[usize]) -> osis_crypto::Epoch {
    let rot = BTreeSet::from([Role::Sync, Role::Read]);
    let made = rotate_as(lp, W, g, &rot, &[(left, None)]).unwrap();
    for i in to {
        send_skipping(lp, W, *i, &BTreeSet::new());
    }
    *made.iter().find(|e| lp.peers[W].engine.epochs(&g).unwrap().read.get(e).is_some()).unwrap()
}

/// Peer `i` puts a reader box of `g`'s newest read epoch to `to`, sealed as Seal seals it, its
/// commit stamped `ts` where given (bytes `junk` in place of the sealed box where set).
fn reader_box(lp: &mut LocalPeer, i: usize, g: Tid, to: Tid, ts: Option<Ts>, junk: bool) {
    lp.peers[i].engine.run(|tx| {
        let me = tx.core.tid();
        let epochs = tx.core.epochs(&g).unwrap();
        let super::members::Sealed::Boxed(rcpt) = super::members::sealed_granted(tx, &me, &g, &to, Role::Read)? else { panic!("no keyset of {to} to seal to") };
        let mut w = osis_keys::box_holder(&g, &epochs, &osis_keys::HistoryBoxes::new(), &rcpt, &BTreeSet::from([Role::Read]), &mut *tx.rng)?.unwrap();
        let mut boxes = std::mem::take(&mut w.boxes);
        boxes.retain(|k, _| k.role == Role::Read);
        if junk {
            for b in boxes.values_mut() {
                if let ct::SecretBox::Sealed(sb) = b {
                    let ct::Sealed::X25519MlKem768(bytes) = &mut sb.sealed;
                    bytes.iter_mut().for_each(|x| *x ^= 0x55);
                }
            }
        }
        let mut m = Mutation::new();
        m.ts = ts;
        crate::flows::put_secrets(&mut m, g, &osis_keys::SecretsWrite { readers: boxes, ..Default::default() }, false)?;
        tx.core.skip_writer_rules = ts.is_some();
        let c = crate::engine::Engine::commit_tx(tx, m);
        tx.core.skip_writer_rules = false;
        c.map(|_| ())
    })
    .unwrap();
}

/// The rotations peer `i` makes of `g` before it next writes.
fn rotations_due(lp: &mut LocalPeer, i: usize, g: Tid) -> usize {
    lp.peers[i].engine.ensure_rotated(&g).unwrap().0.commits.len()
}

/// spec/keys.md §14 Re-seal (by a holder of the role): W rotates leaving H out and is gone; R,
/// a reader, re-seals H with a reader box, and H reads the new epoch from R alone (failed with
/// re-seals by nodes that may rotate only: H waited for W for good).
#[test]
fn a_reader_reseals_a_left_out_holder_with_the_writer_gone() {
    let (mut lp, g, tids) = world();
    let e = writer_leaves_out(&mut lp, g, tids[H], &[R]);
    lp.peers[R].engine.reseal_after_pass(&g).unwrap();
    let s = lp.peers[R].engine.get_typed(&g, &ct::SECRETS).unwrap().unwrap();
    assert!(s.readers.keys().any(|k| k.holder.0 == tids[H]), "a reader box");
    send_skipping(&mut lp, R, H, &BTreeSet::new());
    assert_eq!(newest_read(&lp, H, g), Some(e), "H reads the epoch W left it out of");
}

/// spec/sync-status.md §4 Stranded, spec/keys.md §14: a Stranded message reaches a reader,
/// which takes the ask and re-seals the holder at its pass's end (failed: a reader took no
/// report).
#[test]
fn a_reader_takes_a_stranded_report() {
    let (mut lp, g, tids) = world();
    let e = writer_leaves_out(&mut lp, g, tids[H], &[R, H]);
    assert_ne!(newest_read(&lp, H, g), Some(e), "H is left out");
    let keys = lp.peers[H].engine.holder_keys(&tids[H]).unwrap();
    assert!(lp.peers[R].engine.take_stranded(&crate::sync::Unit::thing(g), &tids[H], &keys).unwrap(), "the ask is taken");
    lp.peers[R].engine.reseal_after_pass(&g).unwrap();
    send_skipping(&mut lp, R, H, &BTreeSet::new());
    assert_eq!(newest_read(&lp, H, g), Some(e));
}

/// spec/keys.md §4 Reader boxes, its holder clause: R's reader box to N, which holds nothing on
/// `g`, makes no box departure, so W rotates nothing (failed with the clause off: W rotated).
#[test]
fn a_reader_box_to_a_non_holder_forces_no_rotation() {
    let (mut lp, g, tids) = world();
    reader_box(&mut lp, R, g, tids[N], None, false);
    send_skipping(&mut lp, R, W, &BTreeSet::new());
    assert_eq!(rotations_due(&mut lp, W, g), 0);
}

/// spec/keys.md §4 Reader boxes, its holder clause: W removes H with a rotation; R's reader box
/// to H at the new epoch counts for nothing (failed with the clause off: a box departure).
#[test]
fn a_reader_box_to_a_removed_holder_forces_no_rotation() {
    let (mut lp, g, tids) = world();
    lp.peers[W].engine.lower(&g, &Lowering { holder: tids[H], new: None, retain: None }).unwrap();
    lp.sync_all().unwrap();
    reader_box(&mut lp, R, g, tids[H], None, false);
    send_skipping(&mut lp, R, W, &BTreeSet::new());
    assert_eq!(rotations_due(&mut lp, W, g), 0);
}

/// spec/keys.md §4 Reader boxes, its order clause: as above, R's box to H stamped before the
/// removal (H held read there) counts for nothing: its commit is ordered before its epoch's
/// rotation commit (failed with the clause off: a box departure).
#[test]
fn a_backdated_reader_box_forces_no_rotation() {
    let (mut lp, g, tids) = world();
    let before = lp.peers[R].engine.core.hlc.next();
    lp.peers[W].engine.lower(&g, &Lowering { holder: tids[H], new: None, retain: None }).unwrap();
    lp.sync_all().unwrap();
    reader_box(&mut lp, R, g, tids[H], Some(before), false);
    send_skipping(&mut lp, R, W, &BTreeSet::new());
    assert_eq!(rotations_due(&mut lp, W, g), 0);
}

/// spec/keys.md §4 Reader boxes, its key clause: W rotates leaving H out; R puts reader boxes
/// at the new epoch to H (an empty key) and to itself (W's box fills that key). Only H's counts
/// (failed with the clause off: both counted).
#[test]
fn a_reader_box_counts_only_at_an_empty_key() {
    let (mut lp, g, tids) = world();
    let e = writer_leaves_out(&mut lp, g, tids[H], &[R]);
    reader_box(&mut lp, R, g, tids[H], None, false);
    reader_box(&mut lp, R, g, tids[R], None, false);
    let counted = lp.peers[R].engine.run(|tx| crate::flows::readers_counted(tx, &g)).unwrap();
    let at: Vec<(Tid, osis_crypto::Epoch)> = counted.keys().map(|k| (k.holder.0, osis_keys::aspects::from_schema(&k.epoch).unwrap())).collect();
    assert_eq!(at, vec![(tids[H], e)]);
}

/// spec/keys.md §4 Reader boxes: a junk reader box beside an honest one at a left-out key
/// hides nothing: H tries each live one.
#[test]
fn a_junk_reader_box_beside_an_honest_one_hides_nothing() {
    let (mut lp, g, tids) = granted(4, &[(R, Role::Read), (H, Role::Read), (N, Role::Read)]);
    let e = writer_leaves_out(&mut lp, g, tids[H], &[R, N]);
    reader_box(&mut lp, N, g, tids[H], None, true);
    reader_box(&mut lp, R, g, tids[H], None, false);
    send_skipping(&mut lp, N, H, &BTreeSet::new());
    send_skipping(&mut lp, R, H, &BTreeSet::new());
    assert_eq!(newest_read(&lp, H, g), Some(e));
}

/// Randomized (spec/keys.md §14 Re-seal by any holder): W rotates leaving one reader out, hands
/// the rotation to some of the others and is gone; the readers and the left-out one then sync
/// in a random order, each completing passes. The left-out reader ends holding the epoch.
#[test]
fn a_left_out_holder_is_resealed_with_the_only_writer_gone() {
    let readers = [1usize, 2, 3, 4];
    for seed in 1..=6u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let (mut lp, g, tids) = granted(5, &readers.map(|i| (i, Role::Read)));
        let left = readers[rng.next(4) as usize];
        let mut to: Vec<usize> = readers.iter().copied().filter(|i| *i != left && rng.next(2) == 0).collect();
        if to.is_empty() {
            to.push(readers.into_iter().find(|i| *i != left).unwrap());
        }
        let e = writer_leaves_out(&mut lp, g, tids[left], &to);
        for _ in 0..3 {
            for _ in 0..6 {
                let (a, b) = (readers[rng.next(4) as usize], readers[rng.next(4) as usize]);
                if a != b {
                    send_skipping(&mut lp, a, b, &BTreeSet::new());
                }
            }
            for i in readers {
                lp.peers[i].engine.reseal_after_pass(&g).unwrap();
            }
        }
        for i in readers.into_iter().filter(|i| *i != left) {
            send_skipping(&mut lp, i, left, &BTreeSet::new());
        }
        assert_eq!(newest_read(&lp, left, g), Some(e), "seed {seed}: the left-out reader {left} holds the epoch");
    }
}


/// spec/keys.md §4 Reader boxes, §14 Re-seal (asked): a junk reader box alone at a left-out key,
/// naming the keyset Seal gives, counts; H, stranded, asks R, and R's re-seal still writes its
/// own box beside it, so H reads the epoch.
#[test]
fn a_junk_reader_box_alone_is_answered_by_a_stranded_ask() {
    let (mut lp, g, tids) = granted(4, &[(R, Role::Read), (H, Role::Read), (N, Role::Read)]);
    let e = writer_leaves_out(&mut lp, g, tids[H], &[R, N, H]);
    reader_box(&mut lp, N, g, tids[H], None, true);
    send_skipping(&mut lp, N, R, &BTreeSet::new());
    send_skipping(&mut lp, N, H, &BTreeSet::new());
    assert_ne!(newest_read(&lp, H, g), Some(e), "H is left out");
    let keys = lp.peers[H].engine.holder_keys(&tids[H]).unwrap();
    lp.peers[R].engine.take_stranded(&crate::sync::Unit::thing(g), &tids[H], &keys).unwrap();
    lp.peers[R].engine.reseal_after_pass(&g).unwrap();
    send_skipping(&mut lp, R, H, &BTreeSet::new());
    assert_eq!(newest_read(&lp, H, g), Some(e), "H reads the epoch past the junk box");
}

/// spec/keys.md §14 Re-seal, the trigger of a node that may rotate: a junk reader box alone at a
/// left-out key hides H from W, which re-seals H in `boxes` at its pass's end (failed with W's
/// trigger reading counted reader boxes: H waited for a rotation, as a sync-only holder that
/// never asks would).
#[test]
fn a_junk_reader_box_alone_hides_no_holder_from_a_writer() {
    let (mut lp, g, tids) = granted(4, &[(R, Role::Read), (H, Role::Read), (N, Role::Read)]);
    let e = writer_leaves_out(&mut lp, g, tids[H], &[R, N, H]);
    reader_box(&mut lp, N, g, tids[H], None, true);
    send_skipping(&mut lp, N, W, &BTreeSet::new());
    lp.peers[W].engine.reseal_after_pass(&g).unwrap();
    send_skipping(&mut lp, W, H, &BTreeSet::new());
    assert_eq!(newest_read(&lp, H, g), Some(e), "W re-seals H past the junk box");
}

/// spec/sync-store.md §3 Claim block: a reader's re-seal carries the claim of the holder it boxes,
/// so a left-out holder, holding no epoch the commit goes under, takes it by its claim (failed:
/// reader boxes gave no claim).
#[test]
fn a_readers_reseal_carries_its_holders_claim() {
    let (mut lp, g, tids) = world();
    writer_leaves_out(&mut lp, g, tids[H], &[R]);
    let c = lp.peers[R].engine.reseal_after_pass(&g).unwrap().commits[0];
    let pk = lp.packages_for(R, H).unwrap().into_iter().find(|p| p.id == c).unwrap();
    let b = osis_commit::CommitBlob::decode(&pk.bytes).unwrap();
    let boxing = lp.peers[R].engine.boxing(&b, &b.header, &[]).unwrap();
    assert!(boxing.iter().any(|x| x.thing == g && x.boxes.contains_key(&tids[H])), "H's claim");
}
