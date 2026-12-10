//! Readable excerpts (spec/sync-judgement.md §2 Certificate blobs; notes/convergence-design.md,
//! Routes): every write deciding a holder's grant goes under the holder's thing unit wrapped
//! under an epoch the holder holds, as its body or as its readable excerpt
//! (`Engine::readable_excerpt`).

#![allow(clippy::unwrap_used)]
use super::tests::{commit_ids, grant, rotate_leaving_out, synced, target_thing};
use crate::local_peer::LocalPeer;
use crate::per_unit::Cert;
use osis_base::{CommitId, Holder, Role, Tid};
use std::collections::BTreeSet;

/// The held role commits at peer `i` deciding `h`'s grant on `g`: each writing it, and each
/// writing the grant of a thing that granted `h` (a hop of its path).
fn deciders(lp: &mut LocalPeer, i: usize, g: Tid, h: Tid) -> BTreeSet<CommitId> {
    let tl = lp.peers[i].engine.core.timelines().get(&g).cloned();
    let Some(tl) = tl else { return BTreeSet::new() };
    let held: Vec<(CommitId, Tid, Tid)> = tl.held_on_owned(g).filter_map(|(_, c, o)| match o.holder {
        Holder::Thing(x) => Some((c.id, c.author, x)),
        Holder::Key(_) => None,
    }).collect();
    let granters: BTreeSet<Tid> = held.iter().filter(|(_, _, x)| *x == h).map(|(_, s, _)| *s).collect();
    held.iter().filter(|(_, _, x)| *x == h || granters.contains(x)).map(|(c, _, _)| *c).collect()
}

/// Whether peer `i` wraps `c`'s body or its readable excerpt under `g`'s thing unit with a roles
/// secret peer `x` holds.
fn reaches(lp: &mut LocalPeer, i: usize, g: Tid, c: &CommitId, x: usize) -> bool {
    let held: Vec<osis_crypto::Secret32> = lp.peers[x].engine.epochs(&g).map(|e| e.role(Role::Sync).epochs().filter_map(|(_, inf)| inf.checked_roles()).collect()).unwrap_or_default();
    let e = &mut lp.peers[i].engine;
    let Some(h) = e.header(c) else { return true };
    let body: Vec<usize> = osis_commit::aspects_on(&h.aspects, &g, |a| &a.tid).collect();
    let mut wraps = vec![e.wrap_secret(&g, Some((c, &body))).unwrap()];
    if let Some(parts) = e.readable_excerpt(&g, c).unwrap() {
        let parts: Vec<usize> = parts.into_iter().collect();
        wraps.push(e.cert_wrap_secret(&g, Some((c, &parts)), Cert::Copy(c)).unwrap());
    }
    wraps.into_iter().flatten().any(|w| held.contains(&w))
}

// spec/sync-opens.md §6 (Served out: a spent credential stands while what decides its ending
// entries is as it was), model `RTC_spent`: peer 1, granted read with may-grant on `g`, grants
// peer 2 read, which peer 0 never hears of; peer 0 rotates, leaving peer 2 out, so peer 2's epoch
// is outdated. Peer 0 then lowers peer 1 to plain read: its frontier drops peer 2's grant, no
// rotation follows (peer 0 knows no departure), and the lowering lies under an epoch peer 2
// lacks. Its readable excerpt, at a certificate epoch that rotation supersedes, is an superseding entry of
// peer 2's epoch logged after any close, so that epoch's superseding mark (and what every superseding mark
// reads) moves with nothing else.
#[test]
fn a_readable_excerpt_logged_after_a_close_moves_the_superseding_mark() {
    let mut lp = synced(3);
    let [h1, h] = [1, 2].map(|i| lp.peers[i].engine.tid());
    let g = target_thing(&mut lp, 0);
    let may = osis_schema::core_types::Grant { may_grant: true, ..grant(Role::Read) };
    lp.peers[0].engine.grant(&g, &h1, &may).unwrap();
    lp.sync(0, 1).unwrap();
    lp.peers[1].engine.grant(&g, &h, &grant(Role::Read)).unwrap();
    lp.sync(1, 2).unwrap();
    let e = lp.peers[2].engine.epochs(&g).and_then(|x| x.role(Role::Sync).newest_held().map(|x| x.0)).unwrap();
    rotate_leaving_out(&mut lp, 0, g, &BTreeSet::from([Role::Read, Role::Sync]), &[]);
    let s = crate::sync::Unit::thing(g);
    let granted = commit_ids(&mut lp, 0);
    let before = lp.peers[0].engine.superseding_mark(&s, Role::Sync, &e).unwrap();
    let all = lp.peers[0].engine.superseding_marks(&s).unwrap();
    let ids = commit_ids(&mut lp, 0);
    lp.peers[0].engine.lower(&g, &crate::flows::Lowering { holder: h1, new: Some(grant(Role::Read)), retain: None }).unwrap();
    let lowering: Vec<CommitId> = commit_ids(&mut lp, 0).difference(&ids).copied().collect();
    assert_eq!(lowering.len(), 1, "the lowering alone, no rotation");
    assert!(lp.peers[0].engine.readable_excerpt(&g, &lowering[0]).unwrap().is_some(), "the lowering has a readable excerpt");
    // the grant and the rotation lie under epochs their certificate epochs reach: no copy
    for c in &granted {
        assert!(lp.peers[0].engine.readable_excerpt(&g, c).unwrap().is_none(), "{c:?} has a readable excerpt");
    }
    assert_ne!(lp.peers[0].engine.superseding_mark(&s, Role::Sync, &e).unwrap(), before, "the superseding mark moved");
    assert_ne!(lp.peers[0].engine.superseding_marks(&s).unwrap(), all, "and what every superseding mark reads");
}

// spec/sync-judgement.md §2 (Readable excerpt: only where the body lies under an epoch its
// certificate epoch does not reach): peer 0 grants peer 1 read on `g`, then removes it with its
// rotation, whose evidence holds the grant: the grant's certificate epoch becomes the removal's
// wrap, newer than the epoch the grant lies under, which every holder of it holds. The grant
// gets no copy.
#[test]
fn a_body_under_an_epoch_its_certificate_epoch_supersedes_gets_no_copy() {
    let mut lp = synced(2);
    let h = lp.peers[1].engine.tid();
    let g = target_thing(&mut lp, 0);
    let ids = commit_ids(&mut lp, 0);
    lp.peers[0].engine.grant(&g, &h, &grant(Role::Read)).unwrap();
    let granted: Vec<CommitId> = commit_ids(&mut lp, 0).difference(&ids).copied().collect();
    lp.sync(0, 1).unwrap();
    lp.peers[0].engine.lower(&g, &crate::flows::Lowering { holder: h, new: None, retain: None }).unwrap();
    for c in &granted {
        assert!(lp.peers[0].engine.readable_excerpt(&g, c).unwrap().is_none(), "the grant {c:?} has a readable excerpt");
    }
}

// spec/crypto.md §4 (Who wraps under what: a certificate epoch is read from role commits'
// headers): peer 0 grants peer 1 read on `g`, then removes it with its rotation; peer 0 rotates
// again, snapshots `keys.0` and `secrets.0` and drops what they cover past `ROLE_KEEP`. The
// removal's header still names the sync epoch it is sealed under, so the removal and the grant
// lie under an epoch peer 1 holds, as body or readable excerpt: an ended holder away past
// `ROLE_KEEP` is told. Failed while the certificate epoch was read from held parts.
#[test]
fn a_removal_past_role_keep_reaches_its_holder() {
    let mut lp = synced(2);
    let h = lp.peers[1].engine.tid();
    let g = target_thing(&mut lp, 0);
    lp.peers[0].engine.grant(&g, &h, &grant(Role::Read)).unwrap();
    lp.sync(0, 1).unwrap();
    lp.peers[0].engine.lower(&g, &crate::flows::Lowering { holder: h, new: None, retain: None }).unwrap();
    lp.advance(1000);
    rotate_leaving_out(&mut lp, 0, g, &BTreeSet::from([Role::Read, Role::Sync]), &[]);
    lp.advance(1000);
    for ak in ["keys.0", "secrets.0"] {
        lp.peers[0].engine.snapshot(&g, &osis_base::Ak::new(ak).unwrap()).unwrap();
    }
    lp.advance(osis_base::format::ROLE_KEEP_MS + 1);
    assert!(super::tests::drop_covered(&mut lp, 0, g) > 0, "the covered bodies drop");
    let ds = deciders(&mut lp, 0, g, h);
    assert!(!ds.is_empty());
    for c in &ds {
        assert!(reaches(&mut lp, 0, g, c, 1), "{c:?} lies under no epoch peer 1 holds");
    }
}
