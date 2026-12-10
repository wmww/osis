//! Entries at epochs no valid rotation made (spec/keys.md §9 Established, the `secrets.0`
//! compaction snapshot). A history add needs only the role its key names and a box only write,
//! so a reader or a writer can key `secrets.0` at a made-up epoch; a snapshot vouches for every
//! epoch it keys, so it leaves those out and never waits for them.

#![allow(clippy::unwrap_used)]
use super::tests::{drop_covered, grant, granted, newest_read, put_on, reads_key, rotate_leaving_out};
use crate::Mutation;
use crate::local_peer::LocalPeer;
use osis_base::{Ak, CommitId, Role, Tid};
use osis_crypto::{Epoch, Secret32};
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

fn secrets_ak() -> Ak {
    Ak::new("secrets.0").unwrap()
}

/// A made-up read epoch of `g` at `n` with a secret of the planter's choosing.
fn made_up(g: &Tid, n: u64, seed: u8) -> (Epoch, Secret32) {
    let s = Secret32::from_bytes([seed; 32]);
    (Epoch::derive(g, Role::Read, n, &s).unwrap(), s)
}

/// Whether a held valid `secrets.0` snapshot of `g` at peer `i` covers commit `c`'s part.
fn covered(lp: &mut LocalPeer, i: usize, g: Tid, c: &CommitId) -> bool {
    let e = &mut lp.peers[i].engine;
    let snaps: Vec<CommitId> = e.core.held_snapshots(&(g, secrets_ak())).map(|x| x.1).collect();
    snaps.iter().any(|s| e.covered(s, c, &g, &secrets_ak()).unwrap() == Some(true))
}

/// Whether peer `i` counts `e` established, names aside, or unsuperseded: what a snapshot keying
/// it would make it.
fn based(lp: &LocalPeer, i: usize, g: Tid, e: &Epoch) -> bool {
    let r = lp.peers[i].engine.epochs(&g).unwrap().read.clone();
    r.established_names_aside().contains_key(e) || r.unsuperseded().contains(e) || r.is_established(e)
}

/// Peer 0 rotates read of `g` (new epoch e, rotation commit R), grants `n` `role` (boxing it at e)
/// and writes `put` under e if given; admin C (peer 3) gets all of it but R, so e is not verified
/// there. Returns e and the grant's commits.
fn granted_before_rotation(lp: &mut LocalPeer, g: Tid, n: Tid, role: Role, put: Option<&str>) -> (Epoch, Vec<CommitId>) {
    let before: BTreeSet<CommitId> = lp.commit_ids(0).into_iter().collect();
    rotate_leaving_out(lp, 0, g, &BTreeSet::from([Role::Read]), &[]);
    let e = newest_read(lp, 0, g).unwrap();
    let rot: BTreeSet<CommitId> = lp.commit_ids(0).into_iter().filter(|c| !before.contains(c)).collect();
    lp.peers[0].engine.grant(&g, &n, &grant(role)).unwrap();
    let gr: Vec<CommitId> = lp.commit_ids(0).into_iter().filter(|c| !before.contains(c) && !rot.contains(c)).collect();
    if let Some(k) = put {
        put_on(lp, 0, g, k, 1);
    }
    for pk in lp.packages_for(0, 3).unwrap().into_iter().filter(|p| !rot.contains(&p.id)) {
        let _ = lp.peers[3].receive(&pk.bytes, pk.blobs.clone());
    }
    assert!(!based(lp, 3, g, &e), "e verified at C without its rotation commit");
    (e, gr)
}

// spec/keys.md §12 Sealing, spec/history.md §5: a grant boxing N at e reaching admin C before e's
// rotation commit R. C compacts: e is not verified there, so the grant's entries stay beside the
// snapshot, and nothing is lost at the nodes where e is current (N keeps its box and reads under
// e). Once R arrives, C's next snapshot carries them and covers the grant.
#[test]
fn unverified_genuine_entry_kept_beside() {
    let (mut lp, g, tids) = granted(5, &[(3, Role::Admin)]);
    let (e, gr) = granted_before_rotation(&mut lp, g, tids[4], Role::Read, Some("w"));
    lp.peers[3].engine.snapshot(&g, &secrets_ak()).unwrap().unwrap();
    lp.advance(osis_base::format::ROLE_KEEP_MS + 1);
    drop_covered(&mut lp, 3, g);
    for c in &gr {
        assert!(!covered(&mut lp, 3, g, c), "the grant covered at C: N's box at e lost with its body");
    }
    lp.sync_all().unwrap();
    let boxed = |lp: &mut LocalPeer, p: usize| {
        let s = lp.peers[p].engine.get_typed(&g, &ct::SECRETS).unwrap().unwrap();
        s.boxes.contains_key(&osis_keys::aspects::box_key(tids[4], Role::Read, &e))
    };
    // the role holders: peers 1 and 2 hold no role on G, so nothing of it
    for p in [0, 3, 4] {
        assert!(boxed(&mut lp, p), "peer {p} lost N's box at e");
    }
    assert!(reads_key(&mut lp, 4, g, "w"), "N reads nothing written under e");
    // R held now: C's next snapshot carries the grant's entries and covers it
    assert!(based(&lp, 3, g, &e));
    lp.advance(1_000);
    lp.peers[3].engine.snapshot(&g, &secrets_ak()).unwrap().unwrap();
    lp.advance(osis_base::format::ROLE_KEEP_MS + 1);
    drop_covered(&mut lp, 3, g);
    assert!(gr.iter().all(|c| covered(&mut lp, 3, g, c)), "the grant stays uncovered once e is verified");
}

// spec/crdt.md §8 (`Absorbed`), spec/history.md §5: a commit writing both a record a `secrets.0`
// snapshot carries and one it leaves out is not absorbed by it, so a node holding the snapshot
// but not the body judges the body not covered and fetches it. The shape: a write grant boxes N
// at the new read epoch e (its rotation commit R not at admin C yet) and at the write epoch C
// verified; C compacts, carrying the write box and leaving the read box out. Invariant: F,
// holding C's snapshot and the grant's header alone, never judges the grant's `secrets.0` part
// covered (else it never fetches it, and N's box at e is lost there). Fails without the fix: the
// snapshot listed the grant in `Absorbed`, so F judged the unheld body covered.
#[test]
fn mixed_commit_not_absorbed() {
    let (mut lp, g, tids) = granted(6, &[(3, Role::Admin), (5, Role::Read)]);
    let (_, gr) = granted_before_rotation(&mut lp, g, tids[4], Role::Write, None);
    let s = lp.peers[3].engine.snapshot(&g, &secrets_ak()).unwrap().unwrap();
    let boxes = |lp: &mut LocalPeer, p: usize| lp.peers[p].engine.get_typed(&g, &ct::SECRETS).unwrap().unwrap().boxes;
    assert!(boxes(&mut lp, 3).keys().any(|k| k.holder == osis_base::Weak(tids[4]) && k.role == Role::Write), "C lacks N's write box");
    // F gets the snapshot whole and the grant as a header alone
    let pk = lp.peers[3].engine.package(&s).unwrap().unwrap();
    lp.peers[5].receive(&pk.bytes, pk.blobs.clone()).unwrap();
    for c in &gr {
        let pk = lp.peers[0].engine.package(c).unwrap().unwrap();
        let header = osis_commit::rewrite(&osis_commit::CommitBlob::decode(&pk.bytes).unwrap(), |_| true).encode();
        let _ = lp.peers[5].receive(&header, Vec::new());
        assert_ne!(lp.peers[5].engine.covered(&s, c, &g, &secrets_ak()).unwrap(), Some(true), "F judges the grant's unheld `secrets.0` body covered: N's box at e is never fetched");
    }
}

// spec/keys.md §9 (Established and current), spec/keys.md §3 Derived and boxed roles: Y is minted with admin g,
// its epochs derived from g's (no keyset). W (peer 1), a writer of g, writes a `secrets.0` part on
// Y boxing reader R (peer 2) at a read epoch of its choosing, with no `keys.0`. No keyset
// establishes that epoch, so no node takes it current: R's writes on Y reach A (peer 0), and A's
// later writes reach R.
#[test]
fn a_box_with_no_keyset_splits_nobody() {
    let (mut lp, g, tids) = granted(3, &[(1, Role::Write), (2, Role::Write)]);
    let y = {
        let mut m = Mutation::new();
        let y = lp.peers[0].engine.new_thing(&mut m, g);
        lp.peers[0].commit(m).unwrap();
        lp.hold(y);
        y
    };
    put_on(&mut lp, 0, y, "before", 1);
    lp.sync_all().unwrap();
    assert!(reads_key(&mut lp, 2, y, "before"));
    let (e, s) = made_up(&y, 5, 7);
    let r = tids[2];
    let mut fake = osis_keys::ThingEpochs::default();
    fake.role_mut(Role::Read).set_secret(e, s.clone());
    fake.role_mut(Role::Read).set_established(e, osis_keys::Provenance::Fixed);
    let rcpt = lp.peers[1].engine.run(|tx| crate::flows::recipient(tx, r, Role::Read)).unwrap();
    let w = lp.peers[1].engine.run(|tx| Ok(osis_keys::box_holder(&y, &fake, &osis_keys::HistoryBoxes::new(), &rcpt, &[Role::Read].into(), &mut *tx.rng)?.unwrap())).unwrap();
    let mut m = Mutation::new();
    crate::flows::put_secrets(&mut m, y, &w, true).unwrap();
    lp.peers[1].engine.commit_hostile(m).unwrap().unwrap();
    lp.sync_all().unwrap();
    // every node seals Y under the same current read epochs, none the box's
    let cur: Vec<Vec<osis_keys::Epoch>> = (0..3).map(|i| lp.peers[i].engine.epochs(&y).unwrap().read.current()).collect();
    assert!(!cur[2].contains(&e), "R takes the boxed epoch current");
    assert!(cur.iter().all(|c| *c == cur[0]), "nodes differ on Y's current read epochs: {cur:?}");
    put_on(&mut lp, 0, y, "by A", 1);
    lp.sync_all().unwrap();
    assert!(reads_key(&mut lp, 2, y, "by A"), "A's write on Y never reaches R");
    assert_eq!(lp.peers[2].engine.role_on(&y).unwrap(), Some(Role::Write), "R's role on Y is not g's");
    put_on(&mut lp, 2, y, "by R", 1);
    lp.sync_all().unwrap();
    assert!(reads_key(&mut lp, 0, y, "by R"), "R's write on Y never reaches A");
}

