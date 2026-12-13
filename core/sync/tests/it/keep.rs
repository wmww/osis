//! Keeping S in a blind store end to end, in a world of product nodes: a grant of sync on a thing with own
//! keys kept in a blind store, a write logged there, pulled and held, then the removal's step registered and the copy
//! dropped, through the engine facade and the modules wherever they are built; the deposits
//! module's deliveries in a node (re-sent only at expiry, not at a restart); and the record blobs
//! readers keep in their own stores.

use crate::harness::World;
use osis_base::{Role, Value};
use osis_engine::sync::Holding;

// spec/sync-store.md §6 (A store moves), spec/sync-judgement.md §6 (Stops): node 1 keeps t's sync
// ID S unread and node 2 reads it. Node 0 removes node 1's account while cut off from node 1, so
// only node 2, learning the removal from node 0, can tell node 1: it serves node 1 the removal's
// role commits, and node 1 drops its copy.
//
// spec/sync-status.md §1 (the sources of S: peers with S open on a connection up now): node 2
// ends S toward node 1 and closes it once node 1 reports reaching its end (a close opens makes on
// a report, not on a message): at quiet neither node counts the other a source of S on a
// connection where S is no member (`World::run` checks every node).
#[test]
fn a_reader_moves_a_removed_store_past_its_keys() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, Holder, three};
    let (mut w, _, s) = three(Gives::Reads, 2);
    w.expect_lost(1);
    let s = osis_blob::Unit::kept(s);
    w.cap = crate::harness::WIDE_CAP;
    assert_eq!(w.engine(1).sync_holder(&s).unwrap(), Some(Holding::Unread));
    assert!(!w.store(1).entries(&s).unwrap().is_empty(), "node 1 keeps S");
    w.partition(0, 1);
    let _ = crate::harness::play(&mut w, &[Remove(0, 0, Holder::Node(1)), Run], String::new());
    assert!(w.store(1).entries(&s).unwrap().is_empty(), "node 1 stopped: {} entries kept", w.store(1).entries(&s).unwrap().len());
    for i in 1..3 {
        let sources: Vec<_> = w.node(i).node.status_of(&s).map(|x| x.sources.into_keys().collect()).unwrap_or_default();
        assert!(sources.iter().all(|c| w.node(i).node.opens().members(*c).contains_key(&s)), "node {i}'s sources of S are members");
    }
}

// spec/sync-opens.md §4 (Admissible: a reader shows the sync proof of each distinct sync key on
// its path), spec/sync-store.md §6 (Test; A store moves): node 1 keeps t's unit S in a blind store, fetched from node 0 alone, and node 2 reads
// it. Node 0 removes node 1 while cut off from it; node 2, learning the removal, has never shown
// node 1 its step (node 1 was cut off from it while that step was the newest), so only a filter
// showing every recorded step lets node 1's Hit on its step open S there to be moved past its
// keys.
#[test]
fn a_reader_moves_a_removed_store_it_never_showed_its_step() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, Holder, world_of};
    let mut w = world_of(0, 3, 3);
    w.expect_lost(1);
    w.cap = crate::harness::WIDE_CAP;
    w.partition(1, 2);
    let _ = crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Syncs), Grant(0, 0, 2, Gives::Reads), Run], String::new());
    let t = w.history.things[0].0;
    let s = osis_blob::Unit::kept(t);
    assert_eq!(w.engine(1).sync_holder(&s).unwrap(), Some(Holding::Unread));
    assert!(!w.store(1).entries(&s).unwrap().is_empty(), "node 1 keeps S");
    w.partition(0, 1);
    let _ = crate::harness::play(&mut w, &[Remove(0, 0, Holder::Node(1)), Run], String::new());
    w.rejoin(1, 2);
    let _ = crate::harness::play(&mut w, &[Run], String::new());
    assert!(w.store(1).entries(&s).unwrap().is_empty(), "node 1 stopped: {} entries kept", w.store(1).entries(&s).unwrap().len());
}

// spec/sync-store.md §6 (Test; A store moves): node 0 lowers node 1 from write to sync and removes it at once while node 1 is still a
// reader source there; node 1 then keeps S in a blind store at the lowering's step and cannot read the
// removal. Its Hit on that step's sync proof, which node 0's filter shows, opens S outdated at node
// 0, which serves it the steps past its keys, and node 1 drops its copy.
#[test]
fn a_reader_moves_a_store_departed_before_it_kept_s_in_a_blind_store() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, Holder, world_of};
    let mut w = world_of(0, 2, 2);
    w.expect_lost(1);
    let _ = crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Writes), Run], String::new());
    let t = w.history.things[0].0;
    let s = osis_blob::Unit::kept(t);
    let _ = crate::harness::play(&mut w, &[Lower(0, 0, Holder::Node(1), Gives::Syncs), Remove(0, 0, Holder::Node(1)), Run], String::new());
    assert!(w.store(1).entries(&s).unwrap().is_empty(), "node 1 stopped: {} entries kept", w.store(1).entries(&s).unwrap().len());
}

/// The record blobs node `i` holds in its own store for `s` at certificate epoch `under` (the epoch its wrap
/// is under: one record blob per certificate epoch, spec/sync-judgement.md §2 Logging certificates).
fn record_blobs(w: &mut World, s: &osis_blob::Unit, i: usize, under: Option<osis_crypto::Epoch>) -> Vec<osis_base::BlobId> {
    let noted = w.engine(i).cert_blobs(s);
    w.store(i).entries(s).unwrap().into_iter().map(|e| e.blob).filter(|b| noted.get(b).is_some_and(|c| c.under == under)).collect()
}

/// The certificate epoch of `s`'s records whose record blob at node `i` carries the most of them, with those
/// records.
fn widest_epoch(w: &mut World, s: &osis_blob::Unit, i: usize) -> (Option<osis_crypto::Epoch>, std::collections::BTreeSet<osis_base::Tid>) {
    let noted = w.engine(i).cert_blobs(s);
    let held: Vec<osis_base::BlobId> = w.store(i).entries(s).unwrap().into_iter().map(|e| e.blob).collect();
    let c = held.iter().filter_map(|b| noted.get(b)).max_by_key(|c| c.tids.len()).expect("a record blob");
    (c.under, c.tids.clone())
}

// spec/sync-judgement.md §2 (Logging certificates: a record blob logged by any node counts once
// opened, while held in the own store): two readers of S each sealing a record blob of the same
// records of one certificate epoch at once (each before it saw the other's) settle, with the writer, on one
// record blob of that certificate epoch in every own store: of the same records the lower ID wins, whoever
// holds it. Built so the writer's is the highest and reader 2's the lowest: the writer and reader
// 1 each take another's in place of their own. None logs another of its own.
#[test]
fn readers_logging_the_same_records_settle_on_one_record_blob() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, world_of};
    let mut w = world_of(0, 3, 3);
    let _ = crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Reads), Grant(0, 0, 2, Gives::Reads), Run], String::new());
    let t = w.history.things[0].0;
    let s = osis_blob::Unit::thing(t);
    let (under, records) = widest_epoch(&mut w, &s, 0);
    assert!(!records.is_empty(), "S carries records");
    let held = |w: &mut World, i: usize| record_blobs(w, &s, i, under);
    // sealed until reader 2's < reader 1's < the writer's
    let writer = held(&mut w, 0);
    assert_eq!(writer.len(), 1, "one record blob of the certificate epoch at the writer: {writer:?}");
    let below = |i: usize, w: &mut World, than: osis_base::BlobId| {
        (0u64..).map(|n| w.engine(i).seal_records(&s, &records, &mut osis_crypto::SeededRng::from_u64(n)).unwrap().expect("sealed")).find(|x| x.0 < than).unwrap()
    };
    let one_blob = below(1, &mut w, writer[0]);
    let two_blob = below(2, &mut w, one_blob.0);
    let lowest = two_blob.0;
    for (i, (blob, bytes, wrap)) in [(1, one_blob), (2, two_blob)] {
        let e = osis_sync::types::Entry { blob, wrap, stamp: None, deposited: true, own: true, role: false, class: osis_blob::Class::Durable, expires: None };
        w.store(i).clone().log(&s, e, Some(bytes), false).unwrap();
    }
    // each reader comes back holding its own
    for i in [1, 2] {
        w.power_off(i);
        w.power_on(i);
    }
    w.run();
    let one = held(&mut w, 0);
    assert_eq!(one, vec![lowest], "the writer holds reader 2's, the lowest");
    for i in [1, 2] {
        assert_eq!(held(&mut w, i), one, "node {i} holds the same one record blob");
        let noted = w.engine(i).cert_blobs(&s);
        assert_eq!(noted.iter().filter(|(_, c)| c.under == under).map(|(b, _)| *b).collect::<Vec<_>>(), one, "node {i} notes only it at its certificate epoch");
        assert!(noted.values().filter(|x| x.under == under).all(|x| x.tids.is_superset(&records)), "it carries every record");
    }
    // the winner then goes from every store (its losers counted only while a source showed them,
    // never fetched again): each node logs a record blob carrying the records anew, and they
    // settle on one again
    let won = one[0];
    for i in 0..3 {
        assert!(w.store(i).clone().drop_entry(&s, &won, Vec::new()).unwrap(), "node {i} held the winner");
    }
    for i in 0..3 {
        w.power_off(i);
        w.power_on(i);
    }
    w.run();
    let again = held(&mut w, 0);
    assert!(again.len() == 1 && again[0] != won, "one fresh record blob at the writer: {again:?}");
    for i in [1, 2] {
        assert_eq!(held(&mut w, i), again, "node {i} holds the fresh record blob");
        assert!(w.engine(i).cert_blobs(&s)[&again[0]].tids.is_superset(&records), "node {i}: it carries every record");
    }
}

/// Node 0 writes t and grants node 1 read; node 1 lets the record blob of one certificate epoch of t's unit
/// S go and logs one of its own of the same records, a higher ID (a loser). (world, S, the certificate epoch,
/// [the winner], node 1's own)
fn reader_holding_a_loser() -> (World, osis_blob::Unit, Option<osis_crypto::Epoch>, Vec<osis_base::BlobId>, osis_base::BlobId) {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, world_of};
    let mut w = world_of(0, 2, 2);
    let _ = crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Reads), Run], String::new());
    let t = w.history.things[0].0;
    let s = osis_blob::Unit::thing(t);
    let (under, _) = widest_epoch(&mut w, &s, 0);
    let won = record_blobs(&mut w, &s, 0, under);
    assert_eq!(won.len(), 1, "one record blob of the certificate epoch at the writer: {won:?}");
    assert_eq!(record_blobs(&mut w, &s, 1, under), won, "the reader holds it");
    let records = w.engine(0).cert_blobs(&s)[&won[0]].tids.clone();
    assert!(w.store(1).clone().unlog_entry(&s, &won[0]).unwrap());
    let own = (0u64..)
        .find_map(|n| {
            let x = w.engine(1).seal_records(&s, &records, &mut osis_crypto::SeededRng::from_u64(n)).unwrap().expect("sealed");
            (x.0 > won[0]).then_some(x)
        })
        .unwrap();
    let e = osis_sync::types::Entry { blob: own.0, wrap: own.2, stamp: None, deposited: true, own: true, role: false, class: osis_blob::Class::Durable, expires: None };
    w.store(1).clone().log(&s, e, Some(own.1), false).unwrap();
    (w, s, under, won, own.0)
}

// spec/sync-judgement.md §2 (Logging certificates: a record blob counts once opened, while held in the
// own store or shown at a source, and of two counted the loser leaves the own store): a reader that
// opened the winner and let it go (it judged it losing while its view of S's records was short)
// holds a loser of its own; the winner, shown at the writer, beats it there, and the reader
// fetches the winner and keeps it in place of its own.
#[test]
fn a_reader_fetches_a_winning_record_blob_it_let_go() {
    let (mut w, s, under, won, _) = reader_holding_a_loser();
    let noted = |w: &mut World, i: usize| record_blobs(w, &s, i, under);
    w.power_off(1);
    w.power_on(1);
    w.run();
    assert_eq!(noted(&mut w, 0), won, "the writer keeps the winner");
    assert_eq!(noted(&mut w, 1), won, "the reader fetched the winner and dropped its own");
}

// spec/sync-judgement.md §2 (Logging certificates: a winner the own store lacks is fetched where
// shown, and a loser leaves once the winner is held): the reader holds a losing record blob of its own
// while the winner is shown only at the writer, which is unreachable. It keeps its own until it
// holds the winner: a source showing a blob it never serves leaves no reader without one.
#[test]
fn a_reader_keeps_a_losing_record_blob_until_it_holds_the_winner() {
    let (mut w, s, under, won, own) = reader_holding_a_loser();
    let noted = |w: &mut World, i: usize| record_blobs(w, &s, i, under);
    w.power_off(0);
    w.power_off(1);
    w.power_on(1);
    w.flush();
    assert_eq!(noted(&mut w, 1), vec![own], "the reader keeps its own while the winner is out of reach");
    w.power_on(0);
    w.run();
    assert_eq!(noted(&mut w, 1), won, "the reader fetched the winner and dropped its own");
}

// spec/sync-store.md §3 (Head: any rotation moves it), §6 (A store moves), spec/sync-opens.md §6
// (whether or not a connection holds the record): node 0, an admin, rotates t's mint admin's write secret (moving t's derived one) while
// node 1 (keeping S in a blind store) is apart from every reader, its record held by no connection; once
// they meet again node 1's head moves to node 0's, with nothing else moving.
#[test]
fn a_rotation_while_a_store_is_away_moves_its_head_when_back() {
    use crate::harness::history::{Gives, three};
    let (mut w, t, s) = three(Gives::Reads, 2);
    let s = osis_blob::Unit::kept(s);
    w.cap = crate::harness::WIDE_CAP;
    w.partition(0, 1);
    w.partition(1, 2);
    w.run();
    let a0 = w.node(0).account.unwrap();
    w.write(0, |e| e.rotate_boxing_only(&[e.mint_admin(&t).unwrap()], &[Role::Write], &[a0])).unwrap().expect("a rotation");
    w.run();
    let head = w.engine(0).unit_head(&t).unwrap().unwrap().head.id();
    let at1 = |w: &World| w.store(1).head_id(&s).unwrap();
    assert_ne!(at1(&w), Some(head), "away: not moved");
    w.heal();
    w.run();
    assert_eq!(at1(&w), Some(head), "back: moved");
}

// spec/sync-store.md §3 (Head: a current epoch covering not every departure the node knows is
// blocked at the head, and the node takes nothing under it), §6 (Stamp): node 2, an admin, removes
// itself while node 0 is away, so no epoch of sync, write or admin covers its departure at node 1
// (keeping S in a blind store): node 1's store serves a head naming no key, not the one before. Fails with
// a head blocked whole left as it stood (the store kept taking node 2's stamps).
#[test]
fn a_head_blocked_whole_is_served() {
    use crate::harness::history::{Gives, three};
    use osis_engine::flows::grants::Lowering;
    let (mut w, t, s) = three(Gives::Writes, 2);
    let s = osis_blob::Unit::kept(s);
    let a2 = w.node(2).account.unwrap();
    w.write(0, |e| e.grant(&t, &a2, &crate::harness::grant(Role::Admin))).unwrap();
    w.run();
    let before = w.store(1).head(&s).unwrap().expect("node 1 serves a head");
    assert!(!before.write.is_empty(), "a head write key");
    w.partition(0, 1);
    w.partition(0, 2);
    w.write(2, |e| e.lower(&t, &Lowering { holder: a2, new: None, retain: None })).unwrap();
    w.run();
    let judged = w.engine(1).unit_head(&t).unwrap().unwrap().head.clone();
    assert!(judged.is_empty(), "every epoch blocked at node 1: {judged:?}");
    let served = w.store(1).head(&s).unwrap().expect("a head");
    assert!(served.write.is_empty() && served.keys(osis_crypto::RoleKey::Sync).is_empty(), "served blocked, not the head before: {served:?}");
}

// spec/sync-opens.md §4 (One open rule), §6, spec/sync-judgement.md §6 (Stops): node 1 keeps t
// unread and is removed; node 0 writes t after: node 1's store takes no entry of that write and
// node 1 holds no sync secret its removal's rotation made.
#[test]
fn a_removed_sync_holder_gets_nothing_past_its_removal() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, Holder, three};
    let (mut w, t, s) = three(Gives::Reads, 2);
    w.expect_lost(1);
    let s = osis_blob::Unit::kept(s);
    assert_eq!(w.engine(1).sync_holder(&s).unwrap(), Some(Holding::Unread));
    let kept: Vec<_> = w.engine(1).kept_sync_secrets(&s).unwrap().iter().map(|(e, _)| *e).collect();
    let _ = crate::harness::play(&mut w, &[Remove(0, 0, Holder::Node(1)), Run], String::new());
    let c = w.set_value(0, t, "after").unwrap();
    w.run();
    let blobs = w.engine(0).commit_blobs(&c).unwrap();
    assert!(!blobs.is_empty(), "the write is logged");
    assert!(w.store(1).entries(&s).unwrap().iter().all(|e| !blobs.contains(&e.blob)), "node 1 took none of the write");
    assert!(w.engine(1).kept_sync_secrets(&s).unwrap().iter().all(|(e, _)| kept.contains(e)), "nor the removal's sync secret");
}

// spec/sync-opens.md §4 (One open rule: an older step's sync proof opens S served up to that
// step's end), §6 (Outdated member: a reader behind is served the rotations it lacks, then opens S
// whole by its new proof): node 2 reads t and is away while node 0 rotates t and writes it; back,
// it reads the write, and every member of S it has open is open whole (no `until`).
#[test]
fn a_reader_behind_catches_up_by_its_older_proof_then_opens_whole() {
    use crate::harness::history::{Gives, three, value_ak};
    let (mut w, t, s) = three(Gives::Reads, 2);
    let s = osis_blob::Unit::thing(s);
    w.partition(0, 2);
    w.partition(1, 2);
    w.write(0, |e| e.rotate_leaving_out(&t, &[Role::Sync, Role::Read, Role::Write, Role::Admin], &[])).unwrap().expect("a rotation");
    w.set_value(0, t, "rotated");
    w.run();
    w.rejoin(0, 2);
    w.rejoin(1, 2);
    w.run();
    assert_eq!(w.engine(2).get(&t, &value_ak()).unwrap(), Some(Value::Str("rotated".into())), "node 2 caught up");
    let sources: Vec<_> = w.node(2).node.status_of(&s).map(|x| x.sources.into_keys().collect()).unwrap_or_default();
    assert!(!sources.is_empty(), "node 2 shares S");
    for c in sources {
        let m = w.node(2).node.opens().members(c).get(&s).cloned().expect("a member");
        assert_eq!(m.outdated, None, "S open whole");
    }
}


/// Each unit node `i` syncs, with the blobs it holds there.
fn held_blobs(w: &mut World, i: usize) -> std::collections::BTreeSet<(osis_blob::Unit, osis_base::BlobId)> {
    let units: Vec<osis_blob::Unit> = w.engine(i).sync_set().unwrap().ids.keys().copied().collect();
    units.into_iter().flat_map(|s| w.store(i).entries(&s).unwrap().into_iter().map(move |e| (s, e.blob))).collect()
}

/// The commits of `blobs` as node `i` holds them (a blind store opens none but role entries).
fn commits_of(w: &mut World, i: usize, blobs: impl IntoIterator<Item = osis_base::BlobId>) -> std::collections::BTreeSet<osis_base::CommitId> {
    blobs.into_iter().filter_map(|b| w.engine(i).blob_commit(&b)).collect()
}

// spec/sync-set.md §2 (Units: a commit goes under every unit whose scope holds a thing it touches,
// T's kept unit's scope its readable closure): node 0 makes T and X, X written `k` times;
// node 1 keeps T in a blind store, node 2 (never meeting node 1, so holding no kept unit) reads T and X, and
// T reads X. Node 0 attaches X to T (T's strong to X): node 2, a reader of both, takes the
// strong's commit alone, and node 1 takes every body of X under T's kept unit, whatever `k`
// (fails with a kept unit carrying only its own thing's commits: node 1 takes the strong alone).
#[test]
fn an_attach_costs_its_size_only_toward_blind_stores_of_the_enclosing_bag() {
    use crate::harness::script::*;
    for k in [1, 4] {
        let mut w = crate::harness::history::world_of(0, 3, 3);
        let mut steps = vec![Partition(1, 2), New(0), New(0), Grant(0, 0, 1, Syncs), Grant(0, 0, 2, Reads), Grant(0, 1, 2, Reads), Rotate(0, 0), Give(0, 1, Holder::Thing(0), Reads)];
        steps.extend(std::iter::repeat_n(Write(0, 1), k));
        steps.push(Run);
        let _ = crate::harness::play(&mut w, &steps, String::new());
        let (t, x) = (w.history.things[0].0, w.history.things[1].0);
        let kept = osis_blob::Unit::kept(t);
        let x_blobs: Vec<_> = w.store(0).entries(&osis_blob::Unit::thing(x)).unwrap().into_iter().map(|e| e.blob).collect();
        // X's bodies, not the certificates its thing unit carries: T's blind stores take those of T's
        // walk by T's thing unit
        let xu = osis_blob::Unit::thing(x);
        let x_commits: std::collections::BTreeSet<_> = commits_of(&mut w, 0, x_blobs).into_iter().filter(|c| w.engine(0).sync_bodies(c).unwrap().get(&(xu, None)).is_some_and(|m| !m.certificate)).collect();
        let (before1, before2) = (held_blobs(&mut w, 1), held_blobs(&mut w, 2));
        let _ = crate::harness::play(&mut w, &[Strong(0, Some(0), 1), Run], String::new());
        let (after1, after2) = (held_blobs(&mut w, 1), held_blobs(&mut w, 2));
        assert!(!after2.iter().any(|(s, _)| *s == kept), "k {k}: node 2 holds no kept unit");
        let new2 = commits_of(&mut w, 0, after2.difference(&before2).map(|(_, b)| *b));
        assert_eq!(new2.len(), 1, "k {k}: node 2 takes one commit, the strong");
        assert!(!x_commits.contains(new2.first().unwrap()), "k {k}: the strong is no commit of X's");
        let had1 = commits_of(&mut w, 0, before1.iter().filter(|(s, _)| *s == kept).map(|(_, b)| *b));
        let new1 = commits_of(&mut w, 0, after1.difference(&before1).filter(|(s, _)| *s == kept).map(|(_, b)| *b));
        assert!(after1.difference(&before1).all(|(s, _)| *s == kept), "k {k}: node 1 takes nothing outside T's kept unit");
        let missing: Vec<_> = x_commits.iter().filter(|c| !had1.contains(c) && !new1.contains(c)).collect();
        assert!(missing.is_empty(), "k {k}: node 1 takes X's {} commits under T's kept unit: {} missing", x_commits.len(), missing.len());
        assert!(new1.difference(&x_commits).count() == 1 && new1.contains(new2.first().unwrap()), "k {k}: node 1 takes X and the strong alone");
    }
}

// spec/sync-judgement.md §2 (Copies: a kept unit carries S's excerpt where it holds a part the walk's excerpt
// does not, and nothing under a sync roles secret but its thing's role entries), spec/sync-set.md
// §2 (Stubs: a blind store follows T's thing unit as a stub, whose walk's excerpt serves it): node 1 keeps
// T unread and node 2 reads it, reaching node 1 alone. Node 3, newly paired to T's admin account,
// gives the public sync on T: the evidence of that role entry (the account's grant to node 3)
// goes in T's thing unit's walk's excerpt and in no copy of T's kept unit, and both node 1 and node 2
// judge the grant. Every certificate T's kept unit needs here is the walk's (T's writers write
// T's content along the paths they grant along), so it carries none: no copy, header-only copy
// or record (fails with a kept unit carrying the walk's copies, its header-only copies or its
// records).
#[test]
fn a_blind_store_judges_role_entries_by_the_thing_units_walk_alone() {
    use crate::harness::script::*;
    let (mut w, t, _) = crate::harness::history::three(Reads, 2);
    w.cap = crate::harness::WIDE_CAP;
    w.partition(0, 2);
    let _ = crate::harness::play(&mut w, &[Pair(0), Partition(3, 2), Run, Give(3, 0, Holder::Public, Syncs), Run], String::new());
    for i in [0, 1, 2] {
        assert!(w.engine(i).roster(&t).contains_key(&osis_base::Tid::PUBLIC), "node {i} judges node 3's grant");
    }
    let kept = osis_blob::Unit::kept(t);
    for c in w.engine(0).commit_ids() {
        let bodies = w.engine(0).sync_bodies(&c).unwrap();
        assert!(!bodies.iter().any(|((s, _), m)| *s == kept && m.certificate), "T's kept unit carries a certificate of {c:?}");
    }
    assert!(w.engine(0).certificate_records(&kept).unwrap().is_empty(), "T's kept unit carries records");
}

// spec/sync-judgement.md §2 (Evidence of a unit: the evidence of each body under S, for each thing
// of S's scope it has a part on): T strongs D, which grants T read; node 1 keeps T in a blind store and
// node 2 reads T and D, reaching node 1 alone. Node 4, newly paired to an account holding write on
// D (on no path T's writers write along), writes D: node 2 takes it from T's kept unit with its
// evidence (node 4's record and its account's grant to it) and reads it.
#[test]
fn a_reader_served_by_a_blind_store_alone_judges_a_closure_things_other_writers() {
    use crate::harness::script::*;
    let mut w = crate::harness::history::world_of(0, 4, 4);
    w.cap = crate::harness::WIDE_CAP;
    let steps = [New(0), New(0), Grant(0, 0, 1, Syncs), Grant(0, 0, 2, Reads), Grant(0, 1, 2, Reads), Rotate(0, 0), Give(0, 1, Holder::Thing(0), Reads), Strong(0, Some(0), 1), Grant(0, 1, 3, Writes), Run, Partition(2, 0), Partition(2, 3), Pair(3), Partition(2, 4), Run, Write(4, 1), Run];
    let _ = crate::harness::play(&mut w, &steps, String::new());
    let d = w.history.things[1].0;
    let want = crate::harness::history::reads(w.engine(4), &d).value;
    assert_eq!(crate::harness::history::reads(w.engine(0), &d).value, want, "node 0 reads node 4's write");
    assert_eq!(crate::harness::history::reads(w.engine(2), &d).value, want, "node 2 reads node 4's write by T's kept unit");
}

// spec/sync-opens.md §6 (outdated: served the superseding entries of its epoch alone, at a node keeping S
// unread too): nodes 1 and 2 keep t in a blind store. Node 2, cut off, is removed; node 0 writes t, then
// rotates it again, so node 1's head moves twice. Node 2 comes back with its older sync proof:
// node 1 serves it its epoch's superseding entries and never the write.
#[test]
fn a_blind_store_serves_a_removed_holder_what_ends_its_epoch_alone() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, Holder, world_of};
    let mut w = world_of(0, 3, 3);
    w.cap = crate::harness::WIDE_CAP;
    let _ = crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Syncs), Grant(0, 0, 2, Gives::Syncs), Run], String::new());
    let t = w.history.things[0].0;
    let s = osis_blob::Unit::kept(t);
    for i in [1, 2] {
        assert_eq!(w.engine(i).sync_holder(&s).unwrap(), Some(Holding::Unread));
    }
    w.partition(0, 2);
    w.partition(1, 2);
    let _ = crate::harness::play(&mut w, &[Remove(0, 0, Holder::Node(2)), Run], String::new());
    let moved = w.store(1).head(&s).unwrap();
    let c = w.set_value(0, t, "after").unwrap();
    w.run();
    let after: Vec<_> = w.engine(0).commit_blobs(&c).unwrap().iter().copied().filter(|b| w.store(1).first_logged(&s, b).unwrap().is_some()).collect();
    assert!(!after.is_empty(), "node 1 logs the write");
    let _ = crate::harness::play(&mut w, &[Rotate(0, 0), Run], String::new());
    assert_ne!(w.store(1).head(&s).unwrap(), moved, "node 1's head moved again");
    w.rejoin(1, 2);
    // node 2 stops at its removal and leaves S: node 1 serves it outdated throughout
    assert!(served_outdated(&mut w, 1, 2, s, &after) > 0, "node 2 shares S with node 1");
}

/// Steps `w` up to a minute: whenever node `to` shares S with node `at`, its member there is
/// ended, and `to` holds none of the blobs `after`. How many steps found it shared.
fn served_outdated(w: &mut World, at: usize, to: usize, s: osis_blob::Unit, after: &[osis_base::BlobId]) -> usize {
    let mut ended = 0;
    let until = w.now().0 + 60_000;
    while w.now().0 < until && w.step_or_wake() {
        for (conn, peer) in w.links_of(at) {
            if let Some(m) = w.node(at).node.opens().members(conn).get(&s).filter(|_| peer == to) {
                assert!(m.outdated.as_ref().is_some_and(|o| !o.at.is_empty()), "node {to} is outdated at its epoch: {:?}", m.outdated);
                ended += 1;
            }
        }
        let held: Vec<_> = w.store(to).entries(&s).unwrap_or_default().into_iter().map(|e| e.blob).filter(|b| after.contains(b)).collect();
        assert!(held.is_empty(), "node {to} was served what was written after its removal: {held:?}");
    }
    ended
}

// spec/sync-opens.md §6 (outdated: served by what each entry is, never where it sits in the log),
// node 1 reads t; node 2, cut off, is removed and node 0 writes t.
// Node 1 then logs a fresh copy of each certificate body superseding node 2's epochs, after the write
// (as a stale writer, or a reader filling newest first, logs an end late): node 2, back, is served
// those copies and never the write (failed under the position ceiling: an end logged after the
// write let it through).
#[test]
fn an_end_logged_late_lets_nothing_else_through() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, Holder, world_of};
    let mut w = world_of(0, 3, 3);
    w.cap = crate::harness::WIDE_CAP;
    let _ = crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Reads), Grant(0, 0, 2, Gives::Reads), Run], String::new());
    let t = w.history.things[0].0;
    let s = osis_blob::Unit::thing(t);
    let old: Vec<_> = w.engine(1).read_credentials(&s).unwrap().unwrap().held.iter().map(|h| h.epoch).collect();
    w.partition(0, 2);
    w.partition(1, 2);
    let _ = crate::harness::play(&mut w, &[Remove(0, 0, Holder::Node(2)), Run], String::new());
    let c = w.set_value(0, t, "after").unwrap();
    w.run();
    let after: Vec<_> = w.engine(0).commit_blobs(&c).unwrap().iter().copied().filter(|b| w.store(1).first_logged(&s, b).unwrap().is_some()).collect();
    assert!(!after.is_empty(), "node 1 logs the write");
    // a fresh blob of each certificate superseding node 2's epochs, logged after the write
    let mut copied = 0;
    let held: Vec<_> = w.store(1).entries(&s).unwrap().into_iter().map(|e| e.blob).collect();
    for e in &old {
        for b in &held {
            if !w.engine(1).supersedes_epoch(&s, Role::Sync, e, b).unwrap() {
                continue;
            }
            let Some(id) = w.engine(1).blob_body(&s, b).unwrap() else { continue };
            if !w.engine(1).sync_body(&s, &id).unwrap().is_some_and(|m| m.certificate) {
                continue;
            }
            let mut rng = osis_crypto::SeededRng::from_u64(7 + copied);
            let Some((sealed, wrap)) = w.engine(1).seal_body(&s, &id, &[], &mut rng).unwrap() else { continue };
            if !w.engine(1).supersedes_epoch(&s, Role::Sync, e, &sealed.id).unwrap() {
                continue;
            }
            let e = osis_sync::types::Entry { blob: sealed.id, wrap, stamp: None, deposited: true, own: true, role: false, class: osis_blob::Class::Durable, expires: None };
            w.store(1).clone().log(&s, e, Some(sealed.blob), false).unwrap();
            copied += 1;
        }
    }
    assert!(copied > 0, "a copy at an old certificate epoch");
    w.rejoin(1, 2);
    assert!(served_outdated(&mut w, 1, 2, s, &after) > 0, "node 2 shares S with node 1");
}

// spec/sync-judgement.md §1 (Unjudged blobs), spec/commits.md §4 (Pending storage): node 0 writes
// t with its clock a day ahead, cut off from readers 1 and 2, which are handed its entry and pend
// the write. They show it to each other alone: each drops its entry after a pass, its pending
// copy carried while the other shows it, so neither fetches it back from the other
// (Unjudged.tla `UJC_pass`: passed round for good) and both let it go. Node 0 back, its showing
// carries the copy: fetched once, its entry gone after a pass, and it applies and is logged once
// the clocks reach it.
#[test]
fn readers_pending_an_entry_let_it_go_and_take_it_back_once_it_applies() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, world_of};
    const DAY: u64 = 86_400_000;
    let mut w = world_of(0, 3, 3);
    let _ = crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Reads), Grant(0, 0, 2, Gives::Reads), Run], String::new());
    let t = w.history.things[0].0;
    let s = osis_blob::Unit::thing(t);
    w.partition(0, 1);
    w.partition(0, 2);
    w.skew(0, DAY as i64);
    let c = w.set_value(0, t, "ahead").expect("written");
    w.run();
    let blobs = w.engine(0).commit_blobs(&c).unwrap();
    let (b, e) = blobs.iter().find_map(|b| Some((*b, w.store(0).entry(&s, b).unwrap()?))).expect("node 0 logged it");
    let bytes = w.bytes(0, &b).expect("its bytes");
    for i in [1, 2] {
        w.store(i).clone().log(&s, osis_sync::types::Entry { own: false, ..e.clone() }, Some(bytes.clone()), false).unwrap();
        // a start opens what its store holds
        w.power_off(i);
        w.power_on(i);
    }
    // any blob of it, node 0's or one a reader sealed
    let logged = |w: &mut World, i: usize| w.engine(i).commit_blobs(&c).unwrap().iter().chain(blobs.iter()).any(|b| w.store(i).entry(&s, b).unwrap().is_some());
    w.run();
    for i in [1, 2] {
        assert!(!w.engine(i).pends(&c) && !logged(&mut w, i), "node {i} let it go");
    }
    w.heal();
    w.run();
    for i in [1, 2] {
        assert!(w.engine(i).pends(&c), "node {i}: node 0's showing carries it");
        assert!(!logged(&mut w, i), "node {i}: its entry left after a pass");
    }
    w.jump(DAY);
    for i in [1, 2] {
        assert!(w.engine(i).holds_commit(&c) && logged(&mut w, i), "node {i} applied and logged it");
    }
}

// spec/commits.md §4 (Pending storage): a pending copy kept by a source's showing alone goes once
// that showing does, a restart between: node 1 reads t, node 2 keeps it in a blind store and holds
// node 0's write from a day ahead, which node 1 pends and, after a pass, keeps by node 2's showing
// alone. Restarted, then node 2's entry gone, node 1 lets the copy go (else it held it for good:
// nothing followed the showing after the start).
#[test]
fn a_pending_copy_kept_by_a_showing_goes_with_it_across_a_restart() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, world_of};
    const DAY: u64 = 86_400_000;
    let mut w = world_of(0, 3, 3);
    let _ = crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Reads), Grant(0, 0, 2, Gives::Syncs), Run], String::new());
    let t = w.history.things[0].0;
    w.partition(0, 1);
    w.skew(0, DAY as i64);
    let c = w.set_value(0, t, "ahead").expect("written");
    w.run();
    w.partition(0, 2);
    let b = w.engine(1).commit_blobs(&c).unwrap()[0];
    let under = w.store(2).naming(&b).unwrap();
    assert!(!under.is_empty(), "node 2 holds it");
    assert!(w.engine(1).pends(&c) && !w.store(1).named(&b).unwrap(), "node 1 keeps the copy, its entry gone");
    w.power_off(1);
    w.power_on(1);
    w.run();
    assert!(w.engine(1).pends(&c), "node 2 still shows it");
    for u in under {
        w.store(2).clone().unlog_entry(&u, &b).unwrap();
    }
    w.run();
    assert!(!w.engine(1).pends(&c), "node 1 let the copy go with node 2's showing");
}

// spec/commits.md §4 (Pending storage): a showing carries a pending copy only from a source
// serving its unit whole. Node 1 reads t and keeps node 0's write from a day ahead, its entry
// gone after a pass, by node 0's showing alone; node 0 then removes it and serves it t outdated,
// its deletions untold (spec/sync-streams.md §4 Outdated members): the copy goes (else kept for
// good: world seed 839452309669).
#[test]
fn a_pending_copy_kept_by_a_showing_goes_once_its_source_serves_it_outdated() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, Holder, world_of};
    const DAY: u64 = 86_400_000;
    let mut w = world_of(0, 2, 2);
    let _ = crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Reads), Run], String::new());
    let t = w.history.things[0].0;
    w.skew(0, DAY as i64);
    let c = w.set_value(0, t, "ahead").expect("written");
    w.run();
    let b = w.engine(1).commit_blobs(&c).unwrap()[0];
    assert!(w.engine(1).pends(&c) && !w.store(1).named(&b).unwrap(), "node 1 keeps the copy, its entry gone");
    let _ = crate::harness::play(&mut w, &[Remove(0, 0, Holder::Node(1)), Run], String::new());
    assert!(!w.engine(1).pends(&c), "node 1 let the copy go");
}
