#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! Role flows over `LocalPeer`: commits are delivered by hand between engines (no units or
//! peers).

use crate::common;
use common::*;
use osis_base::{Clock, CommitId, Tid, Role, Value};
use osis_engine::flows::Lowering;
use osis_engine::local_peer::LocalPeer;
use osis_engine::Mutation;
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

/// Every peer syncs every other (`LocalPeer::sync_all`): each gets what the units it syncs
/// carry, and every certificate.
pub(crate) fn spread(lp: &mut LocalPeer) {
    lp.sync_all().unwrap();
}

/// Delivers commits `ids` of peer `from` to peer `to` as a sync carries them
/// (`LocalPeer::packages_under`), after the record blobs `from` logs under the units `to` syncs
/// (`LocalPeer::send_records`): each holding the parts its bodies under the units `to` syncs as
/// it arrives hold; one with none is not sent. Again while what `to` syncs grows (what arrived
/// brings a unit in: its entries go in the same sync). `to` is first shown `from`'s keys, as a
/// sync shows them (`LocalPeer::meet_keys`).
pub(crate) fn send_carried(lp: &mut LocalPeer, from: usize, to: usize, ids: &[CommitId]) {
    lp.meet_keys(from, to).unwrap();
    let mut seen = osis_engine::local_peer::Synced::new();
    loop {
        let synced = lp.synced(to).unwrap();
        if !osis_engine::local_peer::join(&mut seen, &synced) {
            return;
        }
        lp.send_records(from, to, &synced).unwrap();
        for id in ids {
            if let Some(pk) = lp.package_carried(from, to, id).unwrap() {
                lp.deliver(to, &pk).unwrap();
            }
        }
    }
}

/// `spread` as units carry commits (`SealedPackage`): each peer opens only what the read
/// secrets it holds unwrap.
pub(crate) fn spread_sealed(lp: &mut LocalPeer) {
    spread_sealed_duties(lp, true);
}

/// `spread_sealed` with no peer running its role duty: a lockout stands (a stranded writer
/// rotates at its next step, spec/keys.md §13 Before encrypting, stranded), so what an admin's
/// removal of the vandal does is seen alone.
pub(crate) fn spread_sealed_quiet(lp: &mut LocalPeer) {
    spread_sealed_duties(lp, false);
}

fn spread_sealed_duties(lp: &mut LocalPeer, duties: bool) {
    lp.know_all().unwrap();
    let n = lp.peers.len();
    for _ in 0..2 {
        for a in 0..n {
            if duties {
                lp.role_duties(a).unwrap();
            }
            let ids = lp.peers[a].engine.commit_ids();
            let pks = lp.sealed(a, &ids).unwrap();
            for b in (0..n).filter(|b| *b != a) {
                lp.deliver_sealed(b, &pks).unwrap();
            }
        }
    }
    lp.settle_needs().unwrap();
}

/// Peer `from` writes `v` on `t` and sends it sealed (`SealedPackage`) to every other peer: the
/// peers that read it then. One that does not read it opened none of its bodies (it lacks the key,
/// not the delivery).
pub(crate) fn sealed_write(lp: &mut LocalPeer, from: usize, t: Tid, v: &str) -> BTreeSet<usize> {
    // the writer's step runs its role duty before it writes (sync's `Life`), its rotations sent first
    let mut ids = lp.role_duties(from).unwrap();
    let c = put(lp, from, t, &REG, &s(v));
    ids.push(c);
    let pks = lp.sealed(from, &ids).unwrap();
    assert!(pks.last().is_some_and(|p| p.id == c && !p.entries.is_empty()), "the writer seals its write");
    let mut out = BTreeSet::new();
    for i in (0..lp.peers.len()).filter(|i| *i != from) {
        let left = lp.deliver_sealed(i, &pks).unwrap();
        let reads = lp.peers[i].engine.get(&t, &ak("t:reg.0")).unwrap() == Some(s(v));
        assert_eq!(!left.contains(&c), reads, "peer {i}: opened the write iff it reads");
        if reads {
            out.insert(i);
        }
    }
    out
}



/// Every peer but the sharer (0) follows `link` (`Engine::follow_link`), as a redeemer does before
/// it downloads K's unit: each keeps K and L's chain once received.
pub(crate) fn follow(lp: &mut LocalPeer, link: &osis_blob::ShareLink) {
    for p in lp.peers.iter_mut().skip(1) {
        p.engine.follow_link(link).unwrap();
    }
}

/// A thing whose mint admin is actor `admin`, written by peer `i`, held by every peer
/// (`LocalPeer::hold`): each keeps what it receives of it once it reads it.
pub(crate) fn thing_of(lp: &mut LocalPeer, i: usize, admin: Tid) -> Tid {
    made_of(lp, i, admin, false)
}

/// `thing_of`, minted an actor: things may be minted with it as admin.
pub(crate) fn actor_of(lp: &mut LocalPeer, i: usize, admin: Tid) -> Tid {
    made_of(lp, i, admin, true)
}

fn made_of(lp: &mut LocalPeer, i: usize, admin: Tid, actor: bool) -> Tid {
    let e = &mut lp.peers[i].engine;
    let mut m = Mutation::new();
    let t = if actor { e.new_actor_in(&mut m, admin) } else { e.new_thing(&mut m, admin) };
    m.set(t, &REG, &s("new")).unwrap();
    e.commit(m).unwrap().unwrap();
    lp.hold(t);
    t
}

/// Peer 0 creates an account; peer 1 is paired as its second node: brought back by making an
/// account and pairing (notes/accounts.md).
pub(crate) fn account_two_nodes() -> (LocalPeer, Tid) {
    LocalPeer::cached("flows::account_two_nodes", || {
        let (lp, acc) = LocalPeer::one_account(2, 0, T0).unwrap();
        (lp, acc.thing)
    })
}

/// `n` peers, each with its own account (no pairing); everyone holds everyone's commits:
/// built once per `n` (`LocalPeer::cached`).
pub(crate) fn people(n: usize) -> (LocalPeer, Vec<Tid>) {
    LocalPeer::cached(&format!("flows::people/{n}"), || {
        let mut lp = net(n, 0);
        let mut ps = Vec::new();
        for i in 0..n {
            ps.push(lp.peers[i].engine.tid());
        }
        spread(&mut lp);
        (lp, ps)
    })
}

/// `n` nodes acting for accounts of their own (`LocalPeer::accounts`): built once per `n`.
pub(crate) fn accounts(n: usize) -> (LocalPeer, Vec<Tid>) {
    LocalPeer::cached(&format!("flows::accounts/{n}"), || LocalPeer::accounts(n, 0, crate::common::T0).unwrap())
}

/// `people(n)` with a thing of account 0's granting each `(account, role)` of `grants` in order,
/// spread: the peers, the accounts and the thing. Built once per parameters (`LocalPeer::cached`).
fn granted(n: usize, grants: &[(usize, Role)]) -> (LocalPeer, Vec<Tid>, Tid) {
    let (lp, (ps, t)) = LocalPeer::cached(&format!("flows::granted/{n}/{grants:?}"), || {
        let (mut lp, ps) = people(n);
        let t = thing_of(&mut lp, 0, ps[0]);
        for (k, role) in grants {
            lp.peers[0].engine.grant(&t, &ps[*k], &grant_of(*role)).unwrap();
        }
        spread(&mut lp);
        (lp, (ps, t))
    });
    (lp, ps, t)
}

pub(crate) fn grant_of(role: Role) -> ct::Grant {
    ct::Grant { role, until: None, may_grant: false, retain: false, floor: None }
}

pub(crate) fn newest_read(lp: &LocalPeer, i: usize, t: Tid) -> Option<osis_crypto::Epoch> {
    lp.peers[i].engine.epochs(&t).and_then(|e| e.read.newest_held().map(|x| x.0))
}

// spec/keys.md §13 Rotation duties; spec/commits.md §2: a removal and the target's rotation are one
// commit; the removed holder holds no secret of the new epoch and drops what it lost.
// spec/keys.md §10 (Departure): removed holder, spec/keys.md §15 (drop lost secrets)
#[test]
fn removal_rotates() {
    let (mut lp, ps, d) = granted(3, &[(1, Role::Write), (2, Role::Read)]);
    let pb = ps[1];
    let e0 = newest_read(&lp, 0, d).unwrap();
    assert_eq!(newest_read(&lp, 1, d), Some(e0));
    let done = lp.peers[0].engine.lower(&d, &Lowering { holder: pb, new: None, retain: None }).unwrap();
    assert_eq!(done.commits.len(), 1);
    let c = done.commits[0];
    let h = lp.peers[0].engine.header(&c).unwrap();
    let aks: BTreeSet<&str> = h.aspects.iter().map(|a| a.ak.as_str()).collect();
    assert_eq!(aks, BTreeSet::from(["roles.0", "secrets.0", "keys.0"]));
    assert!(h.frontier.is_some());
    let e1 = newest_read(&lp, 0, d).unwrap();
    assert_ne!(e0, e1);
    // sealed: the removal is wrapped under the epoch it supersedes, so bob still opens it
    spread_sealed(&mut lp);
    assert_eq!(newest_read(&lp, 2, d), Some(e1), "carol is boxed at the new epoch");
    assert_eq!(lp.peers[1].engine.epochs(&d).unwrap().read.secret(&e1), None, "bob is not");
    assert_eq!(lp.peers[1].engine.role_on(&d).unwrap(), None);
    assert_eq!(sealed_write(&mut lp, 0, d, "after"), BTreeSet::from([2]), "bob does not read what follows");
    let lost = lp.peers[1].engine.drop_lost_secrets().unwrap();
    assert!(lost.contains(&d));
    assert!(lp.peers[1].engine.epochs(&d).is_none_or(|e| e.read.held().next().is_none()));
}

// spec/keys.md §11 Encrypting under: a commit giving epochs is judged at the newest current
// epoch, not the superseded one it goes under. Alice removes Carol while Bob removes Dave: once
// Bob's removal reaches her, her own rotation waits (its epoch does not cover Dave's departure),
// and goes, with a grant made after both departures, once her next rotation covers it. Fails
// where a rotation's own wrap is never held back, or where a giving commit is judged by the
// epochs it gives or goes under (her first rotation and the grant would wait for good).
#[test]
fn a_giving_commit_is_judged_at_the_newest_epoch() {
    let (mut lp, ps, d) = granted(4, &[(1, Role::Admin), (2, Role::Read), (3, Role::Read)]);
    let r1 = lp.peers[0].engine.lower(&d, &Lowering { holder: ps[2], new: None, retain: None }).unwrap().commits;
    let other = lp.peers[1].engine.lower(&d, &Lowering { holder: ps[3], new: None, retain: None }).unwrap().commits;
    let wrap = |lp: &mut LocalPeer, c: &CommitId| {
        let e = &mut lp.peers[0].engine;
        let parts = e.body(c).unwrap().unwrap().parts;
        e.wrap_secret(&d, Some((c, &parts))).unwrap()
    };
    assert!(wrap(&mut lp, &r1[0]).is_some(), "its rotation covers what it knows");
    send_carried(&mut lp, 1, 0, &other);
    assert!(wrap(&mut lp, &r1[0]).is_none(), "Dave's departure holds her rotation back");
    let (rot, still) = lp.peers[0].engine.ensure_rotated(&d).unwrap();
    assert!(!rot.commits.is_empty() && still.is_empty());
    let g = lp.peers[0].engine.grant(&d, &ps[2], &grant_of(Role::Read)).unwrap().commits;
    for c in r1.iter().chain(&rot.commits).chain(&g) {
        assert!(wrap(&mut lp, c).is_some(), "{c:?}");
    }
}

/// A peer for forensic and crash checks: small key tree and pages (a shred elsewhere does not
/// incidentally rotate a leaked copy away), every row recorded, faults injectable.
pub(crate) fn forensic_peer(seed: u64, faults: &osis_store::Faults) -> osis_engine::local_peer::Peer {
    let clock = std::sync::Arc::new(osis_base::ManualClock::new(T0));
    let (backend, root) = (osis_store::MemoryBackend::with_faults(faults.clone()), osis_store::MemoryRoot::with_faults(faults.clone()));
    backend.record_history();
    let blob_disk = (osis_store::MemoryBackend::with_faults(faults.clone()), osis_store::MemoryRoot::with_faults(faults.clone()));
    blob_disk.0.record_history();
    let c: std::sync::Arc<dyn osis_base::Clock> = clock.clone();
    let mut engine = osis_engine::Engine::create(Box::new(backend.clone()), Box::new(root.clone()), osis_engine::local_peer::blob_area(&blob_disk, seed).unwrap(), forensic_cfg(), c, Box::new(osis_crypto::SeededRng::from_u64(seed))).unwrap();
    let events = engine.subscribe();
    osis_engine::local_peer::Peer { engine, clock, backend, root, blob_disk, events, restarts: 0, discarded: Vec::new(), discards: 0, redelivered: 0, pulled_anew: Default::default(), given: Default::default(), entries: Default::default() }
}

fn forensic_cfg() -> osis_engine::Config {
    osis_engine::Config { store: osis_store::StoreConfig { arity: 4, page_max: 512, ..osis_store::StoreConfig::default() } }
}

/// Reopens peer `i` over its durable state, its rng seed one no open drew before (the peer's
/// opens and index mixed in, as `Peer::restart` does).
pub(crate) fn reopen(lp: &mut LocalPeer, i: usize) -> osis_engine::Result<()> {
    let p = &mut lp.peers[i];
    p.restarts += 1;
    let seed = p.restarts.wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add(i as u64);
    let c: std::sync::Arc<dyn osis_base::Clock> = p.clock.clone();
    let mut engine = osis_engine::Engine::open(Box::new(p.backend.clone()), Box::new(p.root.clone()), osis_engine::local_peer::blob_area(&p.blob_disk, seed)?, forensic_cfg(), c, Box::new(osis_crypto::SeededRng::from_u64(seed)))?;
    p.events = engine.subscribe();
    p.engine = engine;
    Ok(())
}

pub(crate) fn big(marker: &str) -> String {
    format!("{marker}{}", "x".repeat(400))
}

const SEALED_MARK: &str = "SEALED-MARK-9c41";

// spec/sync-judgement.md §1 (Sealed sections), spec/crypto.md, Deleted stays deleted: bob's commit makes
// y under t, held from his node thing alone, with a value beside a write to x, which alice
// reads through t. She derives y's read secret but does not hold y: of the sealed commit she
// opens x's section and takes y's record alone, never y's value, and no disk of hers ever holds
// it. Fails if a node opens the sections of a thing it merely has the secret for.
#[test]
fn a_section_of_a_thing_not_held_leaves_nothing_on_disk() {
    let mut lp = LocalPeer::of(vec![forensic_peer(0, &osis_store::Faults::new()), forensic_peer(1, &osis_store::Faults::new())], 0).unwrap();
    let pa = lp.peers[0].engine.tid();
    spread(&mut lp);
    let d = lp.peers[1].engine.tid();
    // a thing minted with admin `admin` held from `from`, its value `v`, beside `also` written "x2"
    let make = |lp: &mut LocalPeer, admin: Tid, from: Tid, v: &str, also: Option<Tid>| {
        let e = &mut lp.peers[1].engine;
        let mut m = Mutation::new();
        let t = m.create(e.thing_record(admin, None));
        m.set(t, &REG, &s(v)).unwrap();
        m.op(from, &ct::HOLDS, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Add(Value::Strong(t)) }).unwrap();
        if let Some(x) = also {
            m.set(x, &REG, &s("x2")).unwrap();
        }
        (t, lp.peers[1].commit(m).unwrap().unwrap())
    };
    let pb = lp.peers[1].engine.tid();
    let (t, _) = make(&mut lp, pb, d, "t", None);
    lp.peers[1].engine.set_actor(&t, true).unwrap();
    let (x, _) = make(&mut lp, t, t, "x", None);
    lp.peers[1].engine.grant(&t, &pa, &grant_of(Role::Read)).unwrap();
    lp.hold_at(0, t);
    spread(&mut lp);
    assert_eq!(lp.peers[0].engine.get(&x, &ak("t:reg.0")).unwrap(), Some(s("x")), "alice reads x");
    let (y, c) = make(&mut lp, t, d, &big(SEALED_MARK), Some(x));
    let mut ids = lp.role_duties(1).unwrap();
    ids.push(c);
    let pks = lp.sealed(1, &ids).unwrap();
    lp.deliver_sealed(0, &pks).unwrap();
    let a = &mut lp.peers[0];
    assert_eq!(a.engine.get(&x, &ak("t:reg.0")).unwrap(), Some(s("x2")), "alice reads x's write");
    assert!(!a.engine.closure_holds(&y), "alice does not hold y");
    assert_eq!(found_in(a, SEALED_MARK.as_bytes()), vec![], "y's value on alice's disk");
    assert_eq!(a.engine.get(&y, &ak("t:reg.0")).unwrap(), None, "alice holds no value of y");
}

/// Things of a removal: `d` (bob read, removed), `f` (read by bob only through `d`; `f` and `d`
/// read each other, a role cycle that keeps neither once bob is out), `e` (read by bob directly
/// and through `d`), `mine` (bob's own).
struct Lost {
    lp: LocalPeer,
    faults: osis_store::Faults,
    d: Tid,
    e: Tid,
    f: Tid,
    mine: Tid,
}

const D_MARK: &str = "LOST-D-MARK-31f0";
const F_MARK: &str = "LOST-F-MARK-9c2a";
const E_MARK: &str = "KEPT-E-MARK-5d17";
const MINE_MARK: &str = "MINE-B-MARK-a40e";

/// Alice shares d, e and f with bob as above and writes a marker on each, bob writes one on his
/// own thing, then alice removes bob from d; bob has applied everything, dropped nothing.
fn lost_setup() -> Lost {
    lost_setup_from(false)
}

/// `lost_setup`, bob removed from e instead of d when `from_e` (he still reads e through d):
/// built once per `from_e` (`LocalPeer::cached`); `faults` are bob's device's.
fn lost_setup_from(from_e: bool) -> Lost {
    let (lp, (d, e, f, mine)) = LocalPeer::cached(&format!("flows::lost_setup/{from_e}"), || lost_built(from_e));
    let faults = lp.peers[1].backend.faults().clone();
    Lost { lp, faults, d, e, f, mine }
}

fn lost_built(from_e: bool) -> (LocalPeer, (Tid, Tid, Tid, Tid)) {
    let faults = osis_store::Faults::new();
    let mut lp = LocalPeer::of(vec![forensic_peer(0, &osis_store::Faults::new()), forensic_peer(1, &faults)], 0).unwrap();
    let pa = lp.peers[0].engine.tid();
    let pb = lp.peers[1].engine.tid();
    spread(&mut lp);
    let d = thing_of(&mut lp, 0, pa);
    lp.peers[0].engine.grant(&d, &pb, &grant_of(Role::Read)).unwrap();
    let e = thing_of(&mut lp, 0, pa);
    lp.peers[0].engine.set_actor(&d, true).unwrap();
    lp.peers[0].engine.grant(&e, &d, &grant_of(Role::Read)).unwrap();
    lp.peers[0].engine.grant(&e, &pb, &grant_of(Role::Read)).unwrap();
    let f = thing_of(&mut lp, 0, pa);
    lp.peers[0].engine.grant(&f, &d, &grant_of(Role::Read)).unwrap();
    lp.peers[0].engine.set_actor(&f, true).unwrap();
    lp.peers[0].engine.grant(&d, &f, &grant_of(Role::Read)).unwrap();
    // D refers to F, which bob reads through it
    lp.refer(0, d, f);
    // bob holds what alice shares
    for t in [d, e, f] {
        lp.hold_at(1, t);
    }
    for (t, mark) in [(d, D_MARK), (e, E_MARK), (f, F_MARK)] {
        let mut m = Mutation::new();
        m.set(t, &REG, &s(&big(mark))).unwrap();
        lp.peers[0].engine.commit(m).unwrap();
    }
    let mine = thing_of(&mut lp, 1, pb);
    let mut m = Mutation::new();
    m.set(mine, &REG, &s(&big(MINE_MARK))).unwrap();
    lp.peers[1].engine.commit(m).unwrap();
    spread(&mut lp);
    for (t, mark) in [(d, D_MARK), (e, E_MARK), (f, F_MARK)] {
        assert_eq!(lp.peers[1].engine.get(&t, &ak("t:reg.0")).unwrap(), Some(s(&big(mark))));
        assert!(lp.peers[1].engine.epochs(&t).is_some_and(|x| x.read.held().next().is_some()), "bob holds the secrets");
    }
    let target = if from_e { e } else { d };
    lp.peers[0].engine.lower(&target, &Lowering { holder: pb, new: None, retain: None }).unwrap();
    spread(&mut lp);
    assert_eq!(lp.peers[1].engine.role_on(&d).unwrap(), if from_e { Some(Role::Read) } else { None });
    (lp, (d, e, f, mine))
}

/// Bob reads only e and his own thing, and an attacker holding his device and every row it
/// ever wrote recovers neither lost marker.
fn assert_forgotten(x: &mut Lost) {
    let b = &mut x.lp.peers[1];
    let reg = ak("t:reg.0");
    assert_eq!(b.engine.get(&x.d, &reg).unwrap(), None, "lost content kept");
    assert_eq!(b.engine.get(&x.f, &reg).unwrap(), None, "content lost through d kept");
    assert_eq!(b.engine.get(&x.e, &reg).unwrap(), Some(s(&big(E_MARK))), "content readable by another path forgotten");
    assert_eq!(b.engine.get(&x.mine, &reg).unwrap(), Some(s(&big(MINE_MARK))));
    for t in [x.d, x.f] {
        assert!(b.engine.epochs(&t).is_none_or(|e| e.read.held().next().is_none()), "secrets kept");
    }
    let plain = plaintexts(b);
    for m in [D_MARK, F_MARK] {
        assert!(!plain.iter().any(|p| contains(p, m.as_bytes())), "{m} recovered");
    }
    for m in [E_MARK, MINE_MARK] {
        assert!(plain.iter().any(|p| contains(p, m.as_bytes())), "{m}: the attack finds live content");
    }
}

// spec/keys.md §15 Lost access: a node that learns it lost read access to a thing MUST drop those
// role secrets and every local unit it can no longer read by another path; spec/crypto.md,
// Deleted stays deleted: a node that lost access to data yields nothing it can no longer read.
// spec/keys.md §15 (drop lost secrets)
#[test]
fn removal_erases_lost_content() {
    let mut x = lost_setup();
    // the attack finds the lost content while it is held, and after a restart
    assert!(recoverable(&mut x.lp.peers[1], D_MARK.as_bytes()));
    reopen(&mut x.lp, 1).unwrap();
    assert_eq!(x.lp.peers[1].engine.get(&x.d, &ak("t:reg.0")).unwrap(), Some(s(&big(D_MARK))));
    let lost: BTreeSet<Tid> = x.lp.peers[1].engine.drop_lost_secrets().unwrap().into_iter().collect();
    assert!(lost.contains(&x.d) && lost.contains(&x.f) && !lost.contains(&x.e), "{lost:?}");
    let ev = x.lp.peers[1].drain_events();
    assert!(ev.iter().any(|e| matches!(e, osis_engine::Event::Changed { cause: osis_engine::Cause::LostAccess, changed } if changed.contains(&(x.d, ak("t:reg.0"))))));
    assert_forgotten(&mut x);
    // forgotten for good: after a restart, and a second drop finds nothing
    reopen(&mut x.lp, 1).unwrap();
    assert!(x.lp.peers[1].engine.drop_lost_secrets().unwrap().is_empty());
    assert_forgotten(&mut x);
    // bob keeps syncing what he reads, and only that
    assert_eq!(sealed_write(&mut x.lp, 0, x.e, "later"), BTreeSet::from([1]));
    for t in [x.d, x.f] {
        assert!(sealed_write(&mut x.lp, 0, t, "after").is_empty());
    }
}

// spec/keys.md §15 (drop lost secrets); spec/commits.md §4 (applies in one storage transaction): a transaction lands whole or
// not at all: a crash at any write of the drop leaves bob, reopened, before it (dropping again
// forgets) or after it, never between
#[test]
fn removal_erasure_crash_safe() {
    for n in 0.. {
        let mut x = lost_setup();
        x.faults.at(n, osis_store::Fault::Crash);
        let r = x.lp.peers[1].engine.drop_lost_secrets();
        let crashed = x.faults.crashed();
        assert_eq!(r.is_err(), crashed, "write {n}");
        x.faults.revive();
        // a crash during recovery as well
        x.faults.at(0, osis_store::Fault::Crash);
        let _ = reopen(&mut x.lp, 1);
        x.faults.revive();
        reopen(&mut x.lp, 1).unwrap();
        let kept = x.lp.peers[1].engine.get(&x.d, &ak("t:reg.0")).unwrap();
        if kept.is_some() {
            assert!(crashed, "write {n}");
            assert_eq!(kept, Some(s(&big(D_MARK))), "torn state after a crash at write {n}");
            assert!(x.lp.peers[1].engine.drop_lost_secrets().unwrap().contains(&x.d));
        }
        assert_forgotten(&mut x);
        if !crashed {
            return;
        }
    }
}

// spec/keys.md §15 Lost access: a node that learns it lost read access to a thing MUST drop those
// role secrets and every local unit it can no longer read by another path: the received
// removal's apply leaves the trigger its work, which forgets d and f (not e) with no call by hand
// (node-sync runs it every step), and the attack recovers neither lost marker.
#[test]
fn applied_removal_triggers_forgetting() {
    let mut x = lost_setup();
    assert!(x.lp.peers[1].engine.role_duties_due().unwrap());
    let lost: BTreeSet<Tid> = x.lp.peers[1].engine.role_duties().unwrap().into_iter().collect();
    assert!(lost.contains(&x.d) && lost.contains(&x.f) && !lost.contains(&x.e), "{lost:?}");
    assert!(!x.lp.peers[1].engine.role_duties_due().unwrap());
    assert_forgotten(&mut x);
    // idempotent
    assert!(x.lp.peers[1].engine.role_duties().unwrap().is_empty());
    assert_forgotten(&mut x);
}

// spec/keys.md §15 (When it learns it: a node syncing a unit of the thing keeps syncing it,
// and keeps the secrets, until a complete pass begun after it first judged the loss ends),
// spec/sync-set.md §3 (Stopping: a unit that leaves waits by the release's timing): bob
// holds d, which refers to f, and reads f only through d. Removed from d, bob loses both and
// both leave his node closure, their units still synced. A pass begun before the loss and
// ending after it drops nothing; one begun after does. Fails where the drop does not wait, or
// counts a pass already in flight.
#[test]
fn a_lost_read_drops_after_a_pass_begun_after_the_loss() {
    let mut lp = LocalPeer::of(vec![forensic_peer(0, &osis_store::Faults::new()), forensic_peer(1, &osis_store::Faults::new())], 0).unwrap();
    let pa = lp.peers[0].engine.tid();
    let pb = lp.peers[1].engine.tid();
    spread(&mut lp);
    let d = thing_of(&mut lp, 0, pa);
    lp.peers[0].engine.set_actor(&d, true).unwrap();
    lp.peers[0].engine.grant(&d, &pb, &grant_of(Role::Read)).unwrap();
    let f = thing_of(&mut lp, 0, pa);
    lp.peers[0].engine.grant(&f, &d, &grant_of(Role::Read)).unwrap();
    lp.refer(0, d, f);
    lp.hold_at(1, d);
    spread(&mut lp);
    assert!(lp.peers[1].engine.epochs(&f).is_some_and(|x| x.read.held().next().is_some()), "bob reads f through d");
    let in_flight = lp.peers[1].engine.begin_pass();
    lp.peers[0].engine.lower(&d, &Lowering { holder: pb, new: None, retain: None }).unwrap();
    spread(&mut lp);
    let e = &mut lp.peers[1].engine;
    let pass = |e: &mut osis_engine::Engine, began: u64| {
        for t in [d, f] {
            assert!(!e.closure_holds(&t), "left the node closure");
            let osis_engine::sync::ThingSync::Read(ids) = e.thing_sync(&t).unwrap() else { panic!("still synced read") };
            for s in ids {
                e.note_complete_pass(&s, began).unwrap();
            }
        }
    };
    for t in [d, f] {
        assert!(e.lost_due(&t).unwrap(), "lost");
        assert!(!e.lost_passed(&t).unwrap(), "no pass since the loss: kept");
    }
    pass(e, in_flight);
    for t in [d, f] {
        assert!(!e.lost_passed(&t).unwrap(), "a pass begun before the loss: kept");
    }
    let began = e.begin_pass();
    pass(e, began);
    for t in [d, f] {
        assert!(e.lost_passed(&t).unwrap(), "a pass begun after the loss ended");
    }
}

// spec/keys.md §15 (When it learns it): a reader lowered to sync keeps the thing in a blind
// store at once, its thing unit followed as a stub; the drop of its read secrets still waits for
// a complete pass of that unit begun after the loss, where the role commits behind the lowering
// (a grant again, a removal) come. Fails where the wait counts read units alone (the drop was at
// once).
#[test]
fn a_reader_lowered_to_sync_drops_after_a_pass() {
    let mut lp = LocalPeer::of(vec![forensic_peer(0, &osis_store::Faults::new()), forensic_peer(1, &osis_store::Faults::new())], 0).unwrap();
    let pa = lp.peers[0].engine.tid();
    let pb = lp.peers[1].engine.tid();
    spread(&mut lp);
    let d = thing_of(&mut lp, 0, pa);
    lp.peers[0].engine.grant(&d, &pb, &grant_of(Role::Read)).unwrap();
    lp.hold_at(1, d);
    spread(&mut lp);
    lp.peers[0].engine.lower(&d, &Lowering { holder: pb, new: Some(grant_of(Role::Sync)), retain: None }).unwrap();
    spread(&mut lp);
    let e = &mut lp.peers[1].engine;
    let osis_engine::sync::ThingSync::Unread(ids) = e.thing_sync(&d).unwrap() else { panic!("kept in a blind store") };
    assert!(e.lost_due(&d).unwrap(), "lost");
    assert!(!e.lost_passed(&d).unwrap(), "no pass since the loss: kept");
    let began = e.begin_pass();
    for s in ids.iter().filter(|s| !s.is_kept()) {
        e.note_complete_pass(s, began).unwrap();
    }
    assert!(e.lost_passed(&d).unwrap(), "a pass of its stub unit begun after the loss ended");
}

// spec/keys.md §15 (Lost access): what a drop takes comes back only by a box applied valid.
// Peer 2, an admin lowered to reader beside bob's lowering to sync, grants bob write unaware: at
// bob the grant is invalid and its box gives d's read secrets for reading only, so d is lost.
// The drop takes them and forgets the grant's `secrets.0` part; bob, following d's role
// entries, takes the part again, which gives nothing now: one drop, then nothing due. Fails
// where the drop leaves an invalid box readable (a drop at every pass, for good: world seed 52).
#[test]
fn an_invalid_box_gives_nothing_back_after_a_drop() {
    let (mut lp, ps, d) = granted(3, &[(1, Role::Read), (2, Role::Admin)]);
    lp.peers[0].engine.lower(&d, &Lowering { holder: ps[2], new: Some(grant_of(Role::Read)), retain: None }).unwrap();
    lp.peers[0].engine.lower(&d, &Lowering { holder: ps[1], new: Some(grant_of(Role::Sync)), retain: None }).unwrap();
    lp.advance(1_000);
    lp.peers[2].engine.grant(&d, &ps[1], &grant_of(Role::Write)).unwrap();
    spread(&mut lp);
    let e = &mut lp.peers[1].engine;
    assert!(e.lost_due(&d).unwrap(), "lost: {}", e.why_role(&d));
    assert_eq!(e.role_duties().unwrap(), vec![d], "dropped");
    spread(&mut lp);
    let e = &mut lp.peers[1].engine;
    assert!(!e.lost_due(&d).unwrap(), "nothing given back: {}", e.why_role(&d));
    assert!(e.role_duties().unwrap().is_empty(), "nothing dropped again");
}

// spec/keys.md §15 (Lost access: its own commits go as any other): bob writes on d while alice
// lowers him to sync; once he applies the lowering his write is invalid, and the drop forgets it
// with the rest of d's content. One drop, then nothing due.
#[test]
fn an_own_invalid_part_goes_with_the_access() {
    let (mut lp, ps, d) = granted(2, &[(1, Role::Write)]);
    let mut m = Mutation::new();
    m.op(d, &ak("t:emap+.0"), osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(s("k"))], op: osis_crdt::Op::Set(s("v")) }).unwrap();
    let w = lp.peers[1].engine.write(m).unwrap().unwrap();
    lp.peers[0].engine.lower(&d, &Lowering { holder: ps[1], new: Some(grant_of(Role::Sync)), retain: None }).unwrap();
    lp.sync(0, 1).unwrap();

    let e = &mut lp.peers[1].engine;
    assert!(e.lost_due(&d).unwrap(), "lost");
    assert_eq!(e.role_duties().unwrap(), vec![d], "dropped");
    assert!(e.header(&w.id).is_none(), "its own invalid write forgotten");
    assert!(!e.lost_due(&d).unwrap() && e.lost_timed(&d).unwrap().is_none(), "{}", e.why_role(&d));
    assert!(e.role_duties().unwrap().is_empty(), "nothing dropped again");
}

// spec/keys.md §15 (drop lost secrets): the drop is derived from what is held, so a
// restart between the removal's apply and the drop still forgets.
#[test]
fn lost_access_trigger_survives_restart() {
    let mut x = lost_setup();
    reopen(&mut x.lp, 1).unwrap();
    assert!(x.lp.peers[1].engine.role_duties_due().unwrap());
    assert!(x.lp.peers[1].engine.role_duties().unwrap().contains(&x.d));
    assert_forgotten(&mut x);
    reopen(&mut x.lp, 1).unwrap();
    assert!(!x.lp.peers[1].engine.role_duties_due().unwrap());
    assert_forgotten(&mut x);
}

/// The content values `i` holds of `things` (keys taken from its indexes, so they name what it
/// held whatever goes later).
fn content_keys(lp: &LocalPeer, i: usize, things: &[Tid]) -> Vec<(Tid, osis_base::Ak)> {
    let e = &lp.peers[i].engine;
    things.iter().flat_map(|t| e.core.aspects_of(t).map(|(k, _)| k.clone()).collect::<Vec<_>>()).filter(|(_, a)| a.as_str().starts_with("t:")).collect()
}

fn content(lp: &mut LocalPeer, i: usize, keys: &[(Tid, osis_base::Ak)]) -> Vec<Option<Value>> {
    keys.iter().map(|(t, a)| lp.peers[i].engine.get(t, a).unwrap()).collect()
}

// spec/keys.md §15 (Lost access), then a re-grant: bob's drop forgets in place what only d's
// secrets read, his engine then reading as an open of its store does (values and indexes); a
// commit on d and on e (still read) keeps its e part; granted d again, bob reads every value he
// read before, the d part of that commit joining late.
#[test]
fn a_regrant_brings_back_what_a_drop_forgot() {
    let (mut lp, ps) = people(2);
    let (pa, pb) = (ps[0], ps[1]);
    let d = thing_of(&mut lp, 0, pa);
    let e = thing_of(&mut lp, 0, pa);
    for t in [d, e] {
        lp.peers[0].engine.grant(&t, &pb, &grant_of(Role::Read)).unwrap();
        lp.hold_at(1, t);
    }
    let mut m = Mutation::new();
    m.set(d, &REG, &s("d alone")).unwrap();
    lp.peers[0].engine.commit(m).unwrap().unwrap();
    let mut m = Mutation::new();
    m.set(d, &GONE, &s("both: d")).unwrap();
    m.set(e, &GONE, &s("both: e")).unwrap();
    lp.peers[0].engine.commit(m).unwrap().unwrap();
    spread(&mut lp);
    let keys = content_keys(&lp, 1, &[d, e]);
    let before = content(&mut lp, 1, &keys);
    assert_eq!(before, content(&mut lp, 0, &keys), "bob reads what alice wrote");
    assert!(before.iter().all(Option::is_some) && keys.len() == 4, "{keys:?}");
    lp.peers[0].engine.lower(&d, &Lowering { holder: pb, new: None, retain: None }).unwrap();
    spread(&mut lp);
    let lost = lp.peers[1].engine.drop_lost_secrets().unwrap();
    assert!(lost.contains(&d) && !lost.contains(&e), "{lost:?}");
    let after = content(&mut lp, 1, &keys);
    let kept: Vec<bool> = keys.iter().map(|(t, _)| *t == e).collect();
    assert_eq!(after.iter().map(Option::is_some).collect::<Vec<_>>(), kept, "d forgotten, e kept: {after:?}");
    lp.peers[1].engine.check_index();
    lp.peers[1].engine.reload().unwrap();
    assert_eq!(content(&mut lp, 1, &keys), after, "as an open reads it");
    lp.peers[0].engine.grant(&d, &pb, &grant_of(Role::Read)).unwrap();
    spread(&mut lp);
    assert_eq!(content(&mut lp, 1, &keys), before, "granted again: everything back");
    lp.peers[1].engine.check_index();
}

// spec/keys.md §15 Lost access: only units the node "can no longer read by another path" go: bob,
// removed from e, still reads e through d and keeps everything.
#[test]
fn removal_with_another_path_keeps_all() {
    let mut x = lost_setup_from(true);
    assert_eq!(x.lp.peers[1].engine.role_on(&x.e).unwrap(), Some(Role::Read));
    assert!(x.lp.peers[1].engine.role_duties().unwrap().is_empty());
    assert!(x.lp.peers[1].engine.drop_lost_secrets().unwrap().is_empty());
    let reg = ak("t:reg.0");
    for (t, mark) in [(x.d, D_MARK), (x.e, E_MARK), (x.f, F_MARK), (x.mine, MINE_MARK)] {
        assert_eq!(x.lp.peers[1].engine.get(&t, &reg).unwrap(), Some(s(&big(mark))));
    }
}

// spec/keys.md §9 (Reading-only secrets): a secret from an unchecked box is kept for reading only,
// spec/keys.md §15 Lost access: a planted grant (bad signature, unjudgeable while its author is
// unknown) yields reading-only secrets; once it proves bad and is dropped, they go.
#[test]
fn dropped_pending_grant_drops_reading_secrets() {
    // bob never met alice: her node thing, the grant's author, is unknown to him
    let peer = |seed| osis_engine::local_peer::Peer::new(seed, crate::common::T0).unwrap();
    let mut lp = LocalPeer::apart(vec![peer(1), peer(2)], 0);
    let pa = lp.peers[0].engine.tid();
    let pb = lp.peers[1].engine.tid();
    lp.peers[0].know(&[pb]).unwrap();
    let bobs: Vec<CommitId> = lp.peers[1].engine.commit_ids();
    send_carried(&mut lp, 1, 0, &bobs);
    let g = thing_of(&mut lp, 0, pa);
    let done = lp.peers[0].engine.grant(&g, &pb, &grant_of(Role::Read)).unwrap();
    // the grant's fire never reaches bob: he holds the planted copy alone
    lp.hold_tells(true);
    let grant = *done.commits.last().unwrap();
    let pk = lp.peers[0].engine.package(&grant).unwrap().unwrap();
    let mut blob = osis_commit::CommitBlob::decode(&pk.bytes).unwrap();
    blob.sigs.signature.0[0] ^= 1;
    lp.peers[1].receive(&blob.encode(), pk.blobs.clone()).unwrap();
    assert!(!lp.peers[1].engine.commit_ids().contains(&grant), "its author is unknown: not judged");
    assert!(lp.peers[1].engine.epochs(&g).is_some_and(|e| e.read.holds_any()), "read from the planted box");
    // everything else of alice's arrives, the trigger running after each: kept while the grant
    // cannot be judged, dropped once it proves bad
    let rest: Vec<CommitId> = lp.peers[0].engine.commit_ids().into_iter().filter(|c| *c != grant).collect();
    let mut dropped = false;
    for c in rest {
        send_carried(&mut lp, 0, 1, &[c]);
        let lost = lp.peers[1].engine.role_duties().unwrap();
        dropped |= lost.contains(&g);
    }
    assert!(dropped);
    assert!(lp.peers[1].engine.epochs(&g).is_none_or(|e| !e.read.holds_any()));
}

// spec/keys.md §9 (Reading-only secrets), notes/engine-store.md Rebuild: a pending grant's
// boxes read while its author is unknown, then again once the author's record arrives (the open's
// sweep reads every pending commit's boxes), give the secret the same sources: one per pending
// commit, so a store opened afresh equals the live node.
#[test]
fn a_pending_grant_read_before_and_after_its_author_is_known_is_one_source() {
    let mut lp = LocalPeer::new(2, 0, crate::common::T0).unwrap();
    let pa = lp.peers[0].engine.tid();
    let pb = lp.peers[1].engine.tid();
    lp.peers[0].know(&[pb]).unwrap();
    let bobs: Vec<CommitId> = lp.peers[1].engine.commit_ids();
    send_carried(&mut lp, 1, 0, &bobs);
    let alices: Vec<CommitId> = lp.peers[0].engine.commit_ids();
    let g = thing_of(&mut lp, 0, pa);
    let grant = *lp.peers[0].engine.grant(&g, &pb, &grant_of(Role::Read)).unwrap().commits.last().unwrap();
    // the grant alone, its author unknown: its boxes read for reading only
    let pk = lp.peers[0].engine.package(&grant).unwrap().unwrap();
    lp.peers[1].receive(&pk.bytes, pk.blobs.clone()).unwrap();
    assert!(lp.peers[1].engine.core.created(&pa).is_none());
    assert!(lp.peers[1].engine.epochs(&g).is_some_and(|e| e.read.holds_any()), "read from the pending box");
    // then alice's record
    for id in alices {
        let pk = lp.peers[0].engine.package(&id).unwrap().unwrap();
        lp.peers[1].receive(&pk.bytes, pk.blobs.clone()).unwrap();
    }
    assert!(lp.peers[1].engine.core.created(&pa).is_some(), "alice's record is known");
    lp.peers[1].engine.check_index();
}

// spec/permissions.md §2.3: a holder whose grant carries the may-grant flag grants a new holder up
// to its own role, and cannot change or remove anyone else; a holder leaves by self-removal.
// spec/permissions.md §2.3 (may-grant scope)
#[test]
fn may_grant_power() {
    let (mut lp, ps) = people(3);
    let (pa, pb, pc) = (ps[0], ps[1], ps[2]);
    let d = thing_of(&mut lp, 0, pa);
    lp.peers[0].engine.grant(&d, &pb, &ct::Grant { role: Role::Write, until: None, may_grant: true, retain: false, floor: None }).unwrap();
    spread(&mut lp);
    // bob, a writer, grants carol read, not admin
    assert!(lp.peers[1].engine.grant(&d, &pc, &grant_of(Role::Admin)).is_err());
    lp.peers[1].engine.grant(&d, &pc, &grant_of(Role::Read)).unwrap();
    spread(&mut lp);
    for i in 0..3 {
        assert_eq!(lp.peers[i].engine.roster(&d).get(&pc).map(|e| e.role), Some(Role::Read), "peer {i}");
    }
    assert_eq!(lp.peers[2].engine.role_on(&d).unwrap(), Some(Role::Read));
    // no may-grant holder removes or lowers another holder
    assert!(lp.peers[1].engine.lower(&d, &Lowering { holder: pc, new: None, retain: None }).is_err());
    // a may-grant holder cannot grant an existing holder again
    assert!(lp.peers[1].engine.grant(&d, &pc, &grant_of(Role::Read)).is_err());
    // carol leaves by herself (a reader: no rotation of d is hers to make)
    lp.peers[2].engine.lower(&d, &Lowering { holder: pc, new: None, retain: None }).unwrap();
    spread(&mut lp);
    for i in 0..3 {
        assert!(!lp.peers[i].engine.roster(&d).contains_key(&pc), "peer {i}");
    }
    // the next writer to encrypt under d rotates it (carol departed)
    let (rot, still) = lp.peers[1].engine.ensure_rotated(&d).unwrap();
    assert!(still.is_empty());
    assert_eq!(rot.commits.len(), 1);
}

// notes/removal.md; spec/validity.md §1.7 Frontier, §2.1: the lowerer's frontier,
// from its receipt record, keeps the edits it received and drops the lowered holder's edits
// it never saw (made before) and those made after.
// spec/validity.md §1.7 (frontier received)
#[test]
fn lowering_frontier() {
    const DAY: u64 = 86_400_000;
    let (mut lp, ps, d) = granted(2, &[(1, Role::Write)]);
    let pb = ps[1];
    add_tag(&mut lp, 1, d, "mon");
    sync(&mut lp, 1, 0);
    lp.advance(DAY);
    add_tag(&mut lp, 1, d, "x");
    lp.advance(DAY);
    let scope = lp.peers[0].engine.removal_scope(&d, &pb);
    assert!(scope.contains(&d));
    lp.peers[0].engine.lower(&d, &Lowering { holder: pb, new: None, retain: None }).unwrap();
    lp.advance(DAY);
    add_tag(&mut lp, 1, d, "y");
    spread(&mut lp);
    for i in [0, 1] {
        assert_eq!(tags(&mut lp, i, d), BTreeSet::from(["mon".to_string()]), "node {i}");
    }
}

// notes/permissions.md (roles model: mutual removal): two admins removing each other
// concurrently resolve to the earlier removal; the later one's author was already out, and
// keeps its own side (notes/forks.md, Detection and sides).
// spec/validity.md §1
#[test]
fn mutual_removal() {
    let (mut lp, ps) = people(3);
    let (pa, pb, pc) = (ps[0], ps[1], ps[2]);
    let t = thing_of(&mut lp, 2, pc);
    lp.peers[2].engine.grant(&t, &pa, &grant_of(Role::Admin)).unwrap();
    lp.peers[2].engine.grant(&t, &pb, &grant_of(Role::Admin)).unwrap();
    spread(&mut lp);
    lp.advance(1000);
    lp.peers[0].engine.lower(&t, &Lowering { holder: pb, new: None, retain: None }).unwrap();
    lp.advance(1000);
    lp.peers[1].engine.lower(&t, &Lowering { holder: pa, new: None, retain: None }).unwrap();
    spread(&mut lp);
    // the earlier removal wins at every node but the removed party, which holds its own write
    // first and sides with itself (notes/forks.md, Detection and sides)
    for i in [0, 2] {
        let r = lp.peers[i].engine.roster(&t);
        assert!(r.contains_key(&pa) && !r.contains_key(&pb), "peer {i}: {r:?}");
    }
    let r = lp.peers[1].engine.roster(&t);
    assert!(!r.contains_key(&pa) && r.contains_key(&pb), "peer 1: {r:?}");
}

// spec/validity.md §1.7 Frontier: the remover's frontier lists the writes on its own path by
// commit ID. C grants D (Bob never gets it), then grants Bob admin (Bob gets only that, so C's
// counters are not contiguous at Bob); Bob removes C: his own grant stays covered, so the
// removal stands, while C's grant of D drops.
#[test]
fn remover_lists_its_own_path_writes() {
    let (mut lp, ps, t) = granted(4, &[(2, Role::Admin)]);
    let (pb, pc, pd) = (ps[1], ps[2], ps[3]);
    let before: BTreeSet<CommitId> = lp.peers[2].engine.commit_ids().into_iter().collect();
    lp.peers[2].engine.grant(&t, &pd, &grant_of(Role::Write)).unwrap();
    let mid: BTreeSet<CommitId> = lp.peers[2].engine.commit_ids().into_iter().collect();
    lp.peers[2].engine.grant(&t, &pb, &grant_of(Role::Admin)).unwrap();
    let to_b: Vec<CommitId> = lp.peers[2].engine.commit_ids().into_iter().filter(|c| !mid.contains(c)).collect();
    assert!(mid.len() > before.len() && !to_b.is_empty());
    // with T's history before, what Bob, once granted, syncs of it
    send_carried(&mut lp, 2, 1, &before.iter().chain(&to_b).copied().collect::<Vec<_>>());
    assert_eq!(lp.peers[1].engine.role_on(&t).unwrap(), Some(Role::Admin));
    assert!(!lp.peers[1].engine.roster(&t).contains_key(&pd), "Bob never got C's grant of D");
    lp.advance(1000);
    lp.peers[1].engine.lower(&t, &Lowering { holder: pc, new: None, retain: None }).unwrap();
    // the others get C's grant of D after the removal
    lp.advance(1000);
    spread(&mut lp);
    for i in 0..4 {
        let r = lp.peers[i].engine.roster(&t);
        assert_eq!(r.get(&pb).map(|e| e.role), Some(Role::Admin), "peer {i}");
        assert!(!r.contains_key(&pc) && !r.contains_key(&pd), "peer {i}: {r:?}");
    }
}

/// New commits of peer `i` since `before`.
fn new_ids(lp: &LocalPeer, i: usize, before: &BTreeSet<CommitId>) -> Vec<CommitId> {
    lp.peers[i].engine.commit_ids().into_iter().filter(|c| !before.contains(c)).collect()
}

fn ids(lp: &LocalPeer, i: usize) -> BTreeSet<CommitId> {
    lp.peers[i].engine.commit_ids().into_iter().collect()
}

/// The frontier commit IDs of role commit `c`.
fn frontier_ids(lp: &mut LocalPeer, i: usize, c: &CommitId) -> BTreeSet<CommitId> {
    let h = lp.peers[i].engine.header(c).unwrap();
    h.frontier.as_deref().expect("a frontier").iter().copied().collect()
}

// spec/validity.md §1.7 Frontier (forging a write on the remover's path): C granted Bob admin; Bob removes C
// without having received anything else of C's; C, with a lagging clock, then writes Bob's
// grant with an `until` stamped before the removal. Bob's frontier lists his grant but not the
// forgery: it drops, Bob keeps admin and C stays removed.
#[test]
fn grantor_cannot_backdate_removers_grant() {
    let (mut lp, ps, t) = granted(3, &[(2, Role::Admin)]);
    let (pb, pc) = (ps[1], ps[2]);
    let before = ids(&lp, 2);
    lp.peers[2].engine.grant(&t, &pb, &grant_of(Role::Admin)).unwrap();
    let g = new_ids(&lp, 2, &before);
    spread(&mut lp);
    // C's clock stays behind from here
    let lag = lp.peers[2].clock.as_ref().now_wall_ms();
    lp.advance(60_000);
    lp.peers[2].clock.set(lag);
    lp.peers[1].engine.lower(&t, &Lowering { holder: pc, new: None, retain: None }).unwrap();
    let r = lp.peers[1].engine.commit_ids().into_iter().find(|c| lp.peers[1].engine.header(c).unwrap().frontier.is_some()).unwrap();
    assert!(g.iter().all(|c| frontier_ids(&mut lp, 1, &r).contains(c)), "Bob lists the grant he holds");
    let until = osis_base::Time(lp.peers[0].clock.as_ref().now_wall_ms().0 + 3_600_000);
    let before = ids(&lp, 2);
    lp.peers[2].engine.grant(&t, &pb, &ct::Grant { role: Role::Admin, until: Some(until), may_grant: false, retain: false, floor: None }).unwrap();
    let forged = new_ids(&lp, 2, &before);
    assert!(lp.peers[2].engine.header(&forged[0]).unwrap().ts < lp.peers[1].engine.header(&r).unwrap().ts, "backdated");
    // the others get the forgery after the removal
    lp.advance(1000);
    spread(&mut lp);
    lp.advance(3_700_000);
    for i in 0..3 {
        let ro = lp.peers[i].engine.roster(&t);
        assert_eq!(ro.get(&pb).map(|e| (e.role, e.until)), Some((Role::Admin, None)), "peer {i}");
        assert!(!ro.contains_key(&pc), "peer {i}");
    }
}

// spec/validity.md §1.7 Frontier (at R's point): C rewrites Bob's admin grant with a ts
// ahead of everyone's clock (within MAX_DRIFT) after granting it; Bob then removes C. His
// frontier lists both writes on his chain, so the removal stands either way.
#[test]
fn future_stamped_setter() {
    let (mut lp, ps, t) = granted(4, &[(2, Role::Admin)]);
    let (pb, pc, pd) = (ps[1], ps[2], ps[3]);
    // T's history before: what Bob, once granted, syncs of it
    let base = ids(&lp, 2);
    // C grants D (Bob never gets it), then Bob: C's counters at Bob have a gap
    lp.peers[2].engine.grant(&t, &pd, &grant_of(Role::Write)).unwrap();
    let before = ids(&lp, 2);
    lp.peers[2].engine.grant(&t, &pb, &grant_of(Role::Admin)).unwrap();
    let g = new_ids(&lp, 2, &before);
    send_carried(&mut lp, 2, 1, &base.iter().chain(&g).copied().collect::<Vec<_>>());
    // a rewrite of Bob's grant stamped half an hour ahead
    lp.peers[2].clock.advance(1_800_000);
    let before = ids(&lp, 2);
    lp.peers[2].engine.grant(&t, &pb, &ct::Grant { role: Role::Admin, until: None, may_grant: true, retain: false, floor: None }).unwrap();
    let f = new_ids(&lp, 2, &before);
    send_carried(&mut lp, 2, 1, &f);
    lp.peers[1].engine.lower(&t, &Lowering { holder: pc, new: None, retain: None }).unwrap();
    let r = lp.peers[1].engine.commit_ids().into_iter().find(|c| lp.peers[1].engine.header(c).unwrap().frontier.is_some()).unwrap();
    let listed = frontier_ids(&mut lp, 1, &r);
    assert!(g.iter().chain(&f).all(|c| listed.contains(c)), "both writes on Bob's chain are listed");
    // past the removal's `ts` (C's clock, which Bob's followed): the others get C's grant of D
    // after it
    lp.advance(1_801_000);
    spread(&mut lp);
    for i in 0..4 {
        let ro = lp.peers[i].engine.roster(&t);
        assert_eq!(ro.get(&pb).map(|e| e.role), Some(Role::Admin), "peer {i}");
        assert!(!ro.contains_key(&pc) && !ro.contains_key(&pd), "peer {i}: {ro:?}");
    }
}

// spec/validity.md §1.7 Frontier: the frontier lists the received commits resting on the
// lowered hop, the grant the remover's own authority comes through among them. C grants Y admin
// (W1, resting on C's grant), Y grants Bob admin (resting on Y's, not listed: the lowering puts
// nothing of it in question); Bob holds W1 only as a certificate and never got C's earlier grant
// of E; Bob removes C: W1 is listed, so Y keeps admin, Bob's grant and the removal stand; C's
// grant of E drops.
#[test]
fn intermediate_grantor_covered() {
    let (mut lp, ps, t) = granted(5, &[(2, Role::Admin)]);
    let (pb, pc, py, pe) = (ps[1], ps[2], ps[3], ps[4]);
    // T's history before: what Y, once granted, syncs of it
    let base = ids(&lp, 2);
    lp.peers[2].engine.grant(&t, &pe, &grant_of(Role::Write)).unwrap();
    let before = ids(&lp, 2);
    lp.peers[2].engine.grant(&t, &py, &grant_of(Role::Admin)).unwrap();
    let w1 = new_ids(&lp, 2, &before);
    send_carried(&mut lp, 2, 3, &base.iter().chain(&w1).copied().collect::<Vec<_>>());
    let before = ids(&lp, 3);
    lp.peers[3].engine.grant(&t, &pb, &grant_of(Role::Admin)).unwrap();
    let g = new_ids(&lp, 3, &before);
    send_carried(&mut lp, 3, 1, &base.iter().chain(&g).copied().collect::<Vec<_>>());
    send_carried(&mut lp, 2, 1, &w1);
    assert_eq!(lp.peers[1].engine.role_on(&t).unwrap(), Some(Role::Admin));
    lp.advance(1000);
    lp.peers[1].engine.lower(&t, &Lowering { holder: pc, new: None, retain: None }).unwrap();
    let r = lp.peers[1].engine.commit_ids().into_iter().find(|c| lp.peers[1].engine.header(c).unwrap().frontier.is_some()).unwrap();
    let listed = frontier_ids(&mut lp, 1, &r);
    assert!(w1.iter().all(|c| listed.contains(c)), "C's grant to Y, resting on the lowered hop, is listed");
    let _ = g;
    // the others get C's grant of E after the removal
    lp.advance(1000);
    spread(&mut lp);
    for i in 0..5 {
        let ro = lp.peers[i].engine.roster(&t);
        assert_eq!((ro.get(&pb).map(|e| e.role), ro.get(&py).map(|e| e.role)), (Some(Role::Admin), Some(Role::Admin)), "peer {i}");
        assert!(!ro.contains_key(&pc) && !ro.contains_key(&pe), "peer {i}: {ro:?}");
    }
}

// spec/crdt.md §8 (frontiers and absorbed are no receipts): absorbed commits count only with a held header, spec/validity.md §1,
// §2.6 (a valid s vouches for every write it carries): reader M leaves and X rotates M away; X's
// rotation is compacted away: Alice snapshots `secrets.0` and `keys.0`, so peers drop its blobs,
// header included, and late joiner Bob gets only the snapshots. Bob cannot tell the absorbed
// commit from one X signed ahead, so his removal of X does not list it; Alice, still holding it,
// judges its deltas invalid, but her snapshots vouch for its writes: she, Bob and fresh nodes
// agree, M stays removed.
#[test]
fn late_joiner_after_compaction_agrees() {
    let (mut lp, ps) = people(4);
    let (pa, pb, px, pm) = (ps[0], ps[1], ps[2], ps[3]);
    let t = thing_of(&mut lp, 0, pa);
    let mut obs = reader(&mut lp, 0, t, 0x7700);
    lp.peers[0].engine.grant(&t, &px, &grant_of(Role::Admin)).unwrap();
    lp.peers[0].engine.grant(&t, &pm, &grant_of(Role::Read)).unwrap();
    spread(&mut lp);
    // M leaves; X rotates it away
    lp.peers[3].engine.lower(&t, &Lowering { holder: pm, new: None, retain: None }).unwrap();
    spread(&mut lp);
    let before = ids(&lp, 2);
    let done = lp.peers[2].engine.ensure_rotated(&t).unwrap().0;
    assert_eq!(done.commits.len(), 1, "the rotation");
    let xr = new_ids(&lp, 2, &before);
    send_carried(&mut lp, 2, 0, &xr);
    lp.advance(1000);
    let snap = lp.peers[0].engine.snapshot(&t, &ak("secrets.0")).unwrap().unwrap();
    assert_eq!(lp.peers[0].engine.header(&snap).unwrap().form, osis_commit::Form::Commit);
    lp.peers[0].engine.snapshot(&t, &ak("keys.0")).unwrap().unwrap();
    // Bob joins late: everything Alice holds but X's rotation itself
    lp.peers[0].engine.grant(&t, &pb, &grant_of(Role::Admin)).unwrap();
    let to_b: Vec<CommitId> = lp.peers[0].engine.commit_ids().into_iter().filter(|c| !xr.contains(c)).collect();
    send_carried(&mut lp, 0, 1, &to_b);
    assert_eq!(lp.peers[1].engine.role_on(&t).unwrap(), Some(Role::Admin));
    assert!(xr.iter().all(|c| lp.peers[1].engine.header(c).is_none()), "Bob never got X's rotation");
    assert!(!lp.peers[1].engine.roster(&t).contains_key(&pm));
    lp.advance(1000);
    let before = ids(&lp, 1);
    lp.peers[1].engine.lower(&t, &Lowering { holder: px, new: None, retain: None }).unwrap();
    let br = new_ids(&lp, 1, &before);
    let r = br.iter().copied().find(|c| lp.peers[1].engine.header(c).unwrap().frontier.is_some()).unwrap();
    assert!(xr.iter().all(|c| !frontier_ids(&mut lp, 1, &r).contains(c)), "the unheld absorbed commit is not listed");
    send_carried(&mut lp, 1, 0, &br);
    let aspects: BTreeSet<_> = xr.iter().flat_map(|c| lp.peers[0].engine.header(c).unwrap().aspects.iter().map(|a| (a.tid, a.ak.clone())).collect::<Vec<_>>()).collect();
    let all = lp.peers[0].engine.commit_ids();
    for reversed in [false, true] {
        let i = lp.peers.len();
        { let at = lp.peers[0].engine.wall(); lp.peers.push(fresh_copy(&mut obs, at)); }
        let mut v = all.clone();
        if reversed {
            v.reverse();
        }
        send_carried(&mut lp, 0, i, &v);
        lp.peers[i].reexamine().unwrap();
        for k in [0, 1, i] {
            for (x, a) in &aspects {
                assert_eq!(lp.peers[k].engine.get(x, a).unwrap(), lp.peers[0].engine.get(x, a).unwrap(), "peer {k} {a:?}, reversed {reversed}");
            }
            let roster = lp.peers[k].engine.roster(&t);
            assert!(!roster.contains_key(&pm) && !roster.contains_key(&px), "peer {k}, reversed {reversed}");
        }
    }
}

/// Peers 0 and 1 are nodes of account P (created on 1, 0 paired); peer 2 is Alice (PA): brought
/// back by making an account and pairing (notes/accounts.md).
fn nodes_and_alice() -> (LocalPeer, Tid, Tid, Tid) {
    let (lp, (p, pa, ps)) = LocalPeer::cached("flows::nodes_and_alice", || {
        let (mut lp, acc) = LocalPeer::one_account(2, 0, T0).unwrap();
        lp.peers.swap(0, 1);
        let (_, alice) = lp.add_account(2).unwrap();
        let ps = acc.thing;
        (lp, (acc.thing, alice.thing, ps))
    });
    (lp, p, pa, ps)
}

/// The head of `a`'s unit at peer `k` (spec/sync-store.md §3).
fn head_of(lp: &mut LocalPeer, k: usize, a: &Tid) -> std::sync::Arc<osis_blob::Head> {
    lp.peers[k].engine.unit_head(a).unwrap().unwrap().head.clone()
}

// spec/keys.md §13 Rotation duties, spec/keys.md §12 (Holders), §5 (Stale): the cascade: node d1
// removed from account P, P a writer of holder T, T a writer of doc U. No departure is U's; before
// P's other node encrypts under U it rotates T (its box to P stale), then U (its box to T
// stale); d1 holds neither new secret.
#[test]
fn cascade_two_hops() {
    let (mut lp, p, pa, _) = nodes_and_alice();
    let d1 = lp.peers[0].engine.tid();
    let t = thing_of(&mut lp, 2, pa);
    let u = thing_of(&mut lp, 2, pa);
    lp.peers[2].engine.grant(&t, &p, &grant_of(Role::Write)).unwrap();
    lp.peers[2].engine.set_actor(&t, true).unwrap();
    lp.peers[2].engine.grant(&u, &t, &grant_of(Role::Write)).unwrap();
    lp.refer(2, t, u);
    spread(&mut lp);
    let (t0, u0) = (newest_read(&lp, 1, t).unwrap(), newest_read(&lp, 1, u).unwrap());
    assert_eq!(newest_read(&lp, 0, u), Some(u0), "d1 reads U through P and T");
    // d2 removes d1 from P: P's rotation rides in the removal
    lp.peers[1].engine.lower(&p, &Lowering { holder: d1, new: None, retain: None }).unwrap();
    assert!(lp.peers[1].engine.departures(&u).unwrap().is_empty(), "nothing departed from U");
    // nothing below rotated yet (lazy); before encrypting under U: T, then U
    assert_eq!(newest_read(&lp, 1, t), Some(t0));
    let (done, still) = lp.peers[1].engine.ensure_rotated(&u).unwrap();
    assert!(still.is_empty(), "{still:?}");
    assert_eq!(done.commits.len(), 2, "T then U");
    let ht = lp.peers[1].engine.header(&done.commits[0]).unwrap();
    assert!(ht.aspects.iter().all(|a| a.tid == t));
    let (t1, u1) = (newest_read(&lp, 1, t).unwrap(), newest_read(&lp, 1, u).unwrap());
    assert!(t1 != t0 && u1 != u0);
    assert!(lp.peers[1].engine.ensure_rotated(&u).unwrap().0.commits.is_empty());
    spread(&mut lp);
    assert_eq!(newest_read(&lp, 2, u), Some(u1), "alice is boxed");
    assert!(lp.peers[0].engine.epochs(&u).unwrap().read.secret(&u1).is_none(), "d1 is not");
    assert!(lp.peers[0].engine.epochs(&t).unwrap().read.secret(&t1).is_none());
    assert_eq!(sealed_write(&mut lp, 1, u, "after"), BTreeSet::from([2]), "d1 reads nothing new on U");
    assert_eq!(sealed_write(&mut lp, 1, t, "after"), BTreeSet::from([2]), "nor on T");
}

fn link_spec(target: Tid, role: Role, until: Option<osis_base::Time>) -> osis_engine::flows::LinkSpec {
    osis_engine::flows::LinkSpec { target, role, until, peers: Vec::new(), single_use: false }
}

// spec/crdt.md §3.2 (commit form: own writes first among commits), spec/commits.md §4: a
// redemption signed as L rewrites K's history boxes (remove + put next to the sharer node's
// entries); its deltas must encode canonically whichever way L's and the sharer's tids sort (the
// writer once encoded own writes under the author's own source, out of the reader's order).
#[test]
fn commit_form_redemption_canonical() {
    for l_first in [false, true] {
        let (mut lp, ps) = people(2);
        let (pa, ps1) = (ps[0], ps[1]);
        let d = thing_of(&mut lp, 0, pa);
        let sharer = lp.peers[0].engine.tid();
        // links until one whose L sorts as wanted against the sharer node
        let link = loop {
            let (link, _, _) = lp.peers[0].engine.create_link(&pa, &link_spec(d, Role::Write, None)).unwrap();
            follow(&mut lp, &link);
            if (osis_engine::identity::link_key_tid(&link.seed, link.k) < sharer) == l_first {
                break link;
            }
        };
        sync(&mut lp, 0, 1);
        lp.peers[1].engine.redeem(&link, &ps1, true).unwrap_or_else(|e| panic!("L first {l_first}: {e}"));
        sync(&mut lp, 1, 0);
        assert_eq!(lp.peers[0].engine.roster(&link.k).get(&ps1).map(|e| e.role), Some(Role::Write), "L first {l_first}");
    }
}

// spec/crdt.md §2.2 (a commit the node makes itself is never parked): a redeemer
// whose clock went back two hours after it saw the sharer's commits redeems: the join, signed by
// the link key, is stamped by its HLC, two hours ahead of its wall clock.
#[test]
fn redeem_with_the_clock_set_back() {
    let (mut lp, ps) = people(2);
    let (pa, ps1) = (ps[0], ps[1]);
    let d = thing_of(&mut lp, 0, pa);
    let (link, _, _) = lp.peers[0].engine.create_link(&pa, &link_spec(d, Role::Read, None)).unwrap();
    follow(&mut lp, &link);
    sync(&mut lp, 0, 1);
    let back = lp.peers[1].clock.now_wall_ms().0 - 120 * 60_000;
    lp.peers[1].clock.set(osis_base::Time(back));
    lp.peers[1].engine.redeem(&link, &ps1, true).unwrap();
    sync(&mut lp, 1, 0);
    assert_eq!(lp.peers[0].engine.roster(&link.k).get(&ps1).map(|e| e.role), Some(Role::Read));
}

// spec/links.md §2 (Redeem): a link whose text names a thing K holds no grant on (the
// target is the text's word, unsigned) is not redeemable and its redeem refuses; the true
// target redeems.
#[test]
fn a_link_naming_another_target_grants_nothing() {
    let (mut lp, ps) = people(2);
    let (pa, ps1) = (ps[0], ps[1]);
    let d = thing_of(&mut lp, 0, pa);
    let other = thing_of(&mut lp, 0, pa);
    let (link, _, _) = lp.peers[0].engine.create_link(&pa, &link_spec(d, Role::Read, None)).unwrap();
    follow(&mut lp, &link);
    sync(&mut lp, 0, 1);
    let forged = osis_blob::ShareLink { target: other, ..link.clone() };
    assert!(!lp.peers[1].engine.redeemable(&forged));
    assert!(lp.peers[1].engine.redeem(&forged, &ps1, true).is_err());
    assert!(lp.peers[1].engine.redeemable(&link));
    lp.peers[1].engine.redeem(&link, &ps1, true).unwrap();
}


/// People 0..3 (`people`); 0's thing D and its single-use read link, followed and spread: built
/// once (`LocalPeer::cached`).
fn read_link_followed() -> (LocalPeer, [Tid; 3], Tid, osis_blob::ShareLink) {
    let (lp, (ps, d, link)) = LocalPeer::cached("flows::read_link_followed", || {
        let (mut lp, ps) = people(3);
        let d = thing_of(&mut lp, 0, ps[0]);
        let (link, _, _) = lp.peers[0].engine.create_link(&ps[0], &link_spec(d, Role::Read, None)).unwrap();
        follow(&mut lp, &link);
        spread(&mut lp);
        (lp, ([ps[0], ps[1], ps[2]], d, link))
    });
    (lp, ps, d, link)
}

// spec/links.md §2 Redeem: a stranger redeems a read link: signing as L it grants its
// own thing to K (deposited: read), single use removes L's grant in the same commit, so a
// second redeemer finds no link; the redeemer reads the target through K.
#[test]
fn link_redeem_single_use() {
    let (mut lp, ps) = people(3);
    let (pa, ps1, ps2) = (ps[0], ps[1], ps[2]);
    let d = thing_of(&mut lp, 0, pa);
    let (link, keep, _) = lp.peers[0].engine.create_link(&pa, &link_spec(d, Role::Read, None)).unwrap();
    follow(&mut lp, &link);
    let text = link.to_text().unwrap();
    assert_eq!(osis_blob::ShareLink::from_text(&text).unwrap(), link);
    assert_eq!(lp.peers[0].engine.roster(&link.k).get(&pa).map(|e| e.role), Some(Role::Admin), "K's mint admin, the sharer");
    assert!(lp.peers[0].engine.get(&keep, &ak(osis_engine::flows::LINK_SEED)).unwrap().is_some());
    // the stranger downloads K's unit (here: everything the sharer holds)
    sync(&mut lp, 0, 1);
    let done = lp.peers[1].engine.redeem(&link, &ps1, true).unwrap();
    assert_eq!(done.commits.len(), 1);
    let l = osis_engine::identity::link_key_tid(&link.seed, link.k);
    sync(&mut lp, 1, 0);
    for i in [0, 1] {
        let r = lp.peers[i].engine.roster(&link.k);
        assert_eq!(r.get(&ps1).map(|e| e.role), Some(Role::Read), "peer {i}");
        assert!(!r.contains_key(&l), "peer {i}: single use");
    }
    assert_eq!(lp.peers[1].engine.role_on(&d).unwrap(), Some(Role::Read));
    assert_eq!(newest_read(&lp, 1, d), newest_read(&lp, 0, d));
    // a second redeemer is too late
    spread(&mut lp);
    assert!(lp.peers[2].engine.redeem(&link, &ps2, true).is_err());
    assert_eq!(lp.peers[2].engine.role_on(&d).unwrap(), None);
    // the sharer finalizes the used link: a removal of the absent grant, with its frontier
    // (spec/permissions.md §2.1, spec/links.md §4 Finalized)
    let fin = lp.peers[0].engine.finalize_link(&link.k, &l).unwrap();
    assert!(lp.peers[0].engine.header(&fin.commits[0]).unwrap().frontier.is_some());
}

// spec/links.md §4 (Finalized): a holder of K by may-grant granting L anew after its self-removal writes
// nothing explicit, so L stays due, else any flagged joiner keeps a used link working unaudited.
#[test]
fn a_link_regranted_by_may_grant_is_still_finalized() {
    let (mut lp, ps) = people(2);
    let (pa, ps1) = (ps[0], ps[1]);
    let d = thing_of(&mut lp, 0, pa);
    let (link, _, _) = lp.peers[0].engine.create_link(&pa, &link_spec(d, Role::Read, None)).unwrap();
    follow(&mut lp, &link);
    let l = osis_engine::identity::link_key_tid(&link.seed, link.k);
    sync(&mut lp, 0, 1);
    lp.peers[1].engine.redeem(&link, &ps1, true).unwrap();
    sync(&mut lp, 1, 0);
    lp.peers[0].engine.grant(&link.k, &ps1, &ct::Grant { role: Role::Read, until: None, may_grant: true, retain: false, floor: None }).unwrap();
    sync(&mut lp, 0, 1);
    lp.peers[1].engine.grant(&link.k, &l, &ct::Grant { role: Role::Read, until: None, may_grant: true, retain: false, floor: None }).unwrap();
    sync(&mut lp, 1, 0);
    assert!(lp.peers[0].engine.roster(&link.k).contains_key(&l), "L granted anew");
    assert_eq!(finalize_due_after_pass(&mut lp.peers[0].engine, &link.k), vec![l]);
    lp.peers[0].engine.finalize_link(&link.k, &l).unwrap();
    assert!(!lp.peers[0].engine.roster(&link.k).contains_key(&l));
    assert_eq!(finalize_due_after_pass(&mut lp.peers[0].engine, &link.k), vec![]);
}

// spec/links.md §4 Finalized, spec/validity.md §1: a forged redemption by a second seed holder, stamped before the
// one the sharer saw, stands until the sharer finalizes; its frontier does not cover it.
#[test]
fn single_use_finalization_audits() {
    let (mut lp, [_, ps1, ps2], _, link) = read_link_followed();
    let l = osis_engine::identity::link_key_tid(&link.seed, link.k);
    // the forger redeems first (earlier ts) but the sharer never hears of it before finalizing
    lp.peers[2].engine.redeem(&link, &ps2, true).unwrap();
    lp.peers[1].clock.advance(1000);
    lp.peers[1].engine.redeem(&link, &ps1, true).unwrap();
    sync(&mut lp, 1, 0);
    lp.peers[0].clock.advance(2000);
    lp.peers[0].engine.finalize_link(&link.k, &l).unwrap();
    spread(&mut lp);
    for i in 0..3 {
        let r = lp.peers[i].engine.roster(&link.k);
        assert!(r.contains_key(&ps1) && !r.contains_key(&ps2) && !r.contains_key(&l), "peer {i}: {r:?}");
    }
}

// spec/links.md §4 Finalized, spec/validity.md §1, spec/keys.md §15 What tells it: the race flipped by the finalization. Peer 2 redeems first,
// peer 1 later; peer 1 sees both, loses by its view, and holds K's and the target's secrets for
// reading only (spec/keys.md §9 Reading-only secrets: its redemption is void), dropping none. The
// sharer saw only peer 1's redemption: its finalization drops peer 2's and peer 1 is in, and
// reads the target again by the boxes its redemption holds. Peer 2 drops them then.
#[test]
#[ignore = "issues/void-grant-secret-status.md"]
fn single_use_loser_reads_again_once_finalized() {
    let (mut lp, [_, ps1, ps2], d, link) = read_link_followed();
    let l = osis_engine::identity::link_key_tid(&link.seed, link.k);
    let early = lp.peers[2].engine.redeem(&link, &ps2, true).unwrap().commits;
    lp.peers[1].clock.advance(1000);
    let late = lp.peers[1].engine.redeem(&link, &ps1, true).unwrap().commits;
    send_carried(&mut lp, 2, 1, &early);
    assert!(!lp.peers[1].engine.roster(&link.k).contains_key(&ps1), "peer 1 lost by its view");
    let dropped = lp.peers[1].engine.drop_lost_secrets().unwrap();
    assert!(!dropped.contains(&link.k) && !dropped.contains(&d), "{dropped:?}");
    for t in [link.k, d] {
        let e = lp.peers[1].engine.epochs(&t).unwrap();
        assert!(e.read.holds_any() && !e.read.holds_for_role(), "peer 1 holds {t:?}'s read secrets for reading only");
    }
    send_carried(&mut lp, 1, 0, &late);
    lp.peers[0].clock.advance(2000);
    let fin = lp.peers[0].engine.finalize_link(&link.k, &l).unwrap();
    send_carried(&mut lp, 0, 1, &fin.commits);
    send_carried(&mut lp, 2, 0, &early);
    for i in [0, 1] {
        let r = lp.peers[i].engine.roster(&link.k);
        assert!(r.contains_key(&ps1) && !r.contains_key(&ps2) && !r.contains_key(&l), "peer {i}: {r:?}");
    }
    assert_eq!(lp.peers[1].engine.role_on(&d).unwrap(), Some(Role::Read), "its redemption stands: peer 1 reads by the boxes it kept");
    send_carried(&mut lp, 1, 2, &late);
    send_carried(&mut lp, 0, 2, &fin.commits);
    assert!(!lp.peers[2].engine.roster(&link.k).contains_key(&ps2));
    let dropped = lp.peers[2].engine.drop_lost_secrets().unwrap();
    assert!(dropped.contains(&link.k), "{dropped:?}");
    spread(&mut lp);
    assert_eq!(lp.peers[1].engine.role_on(&d).unwrap(), Some(Role::Read));
    assert_eq!(sealed_write(&mut lp, 0, d, "after"), BTreeSet::from([1]), "the winner reads the target, the loser not");
}

// spec/links.md §1 Bearer use: bearer use reads without writing; `until` expires the link.
#[test]
fn link_bearer_and_until() {
    let (mut lp, ps) = people(2);
    let (pa, ps1) = (ps[0], ps[1]);
    let d = thing_of(&mut lp, 0, pa);
    let until = osis_base::Time(lp.peers[0].engine.wall().0 + 3_600_000);
    let (link, _, _) = lp.peers[0].engine.create_link(&pa, &link_spec(d, Role::Read, Some(until))).unwrap();
    follow(&mut lp, &link);
    sync(&mut lp, 0, 1);
    let before = lp.peers[1].engine.commit_ids().len();
    lp.peers[1].engine.bear(&link).unwrap();
    assert_eq!(newest_read(&lp, 1, d), newest_read(&lp, 0, d), "the bearer reads the target");
    assert_eq!(lp.peers[1].engine.commit_ids().len(), before, "and writes nothing");
    lp.advance(2 * 3_600_000);
    assert!(lp.peers[1].engine.redeem(&link, &ps1, false).is_err(), "expired");
    // the sharer finalizes: a plain removal of L (with a frontier), L's departure for keys: it
    // carries K's rotation (spec/keys.md §13 Rotation duties)
    let l = osis_engine::identity::link_key_tid(&link.seed, link.k);
    let k0 = newest_read(&lp, 0, link.k).unwrap();
    assert!(lp.peers[0].engine.departures(&link.k).unwrap().is_empty(), "past `until` is no departure by itself");
    let fin = lp.peers[0].engine.finalize_link(&link.k, &l).unwrap();
    assert_eq!(fin.commits.len(), 1);
    assert!(lp.peers[0].engine.header(&fin.commits[0]).unwrap().frontier.is_some());
    assert!(!lp.peers[0].engine.roster(&link.k).contains_key(&l));
    let k1 = newest_read(&lp, 0, link.k).unwrap();
    assert_ne!(k0, k1, "the removal rotated K");
    let (rot, still) = lp.peers[0].engine.ensure_rotated(&link.k).unwrap();
    assert!(still.is_empty() && rot.commits.is_empty());
    sync(&mut lp, 0, 1);
    assert!(lp.peers[1].engine.epochs(&link.k).unwrap().read.secret(&k1).is_none(), "the bearer is out");
    assert!(sealed_write(&mut lp, 0, d, "after").is_empty(), "and reads nothing new on the target");
}

/// `link_finalize_due` of `k` once a complete pass of each unit of `k` read here ended, begun now.
fn finalize_due_after_pass(e: &mut osis_engine::Engine, k: &Tid) -> Vec<Tid> {
    e.link_finalize_due(k).unwrap();
    let began = e.begin_pass();
    if let osis_engine::sync::ThingSync::Read(ids) = e.thing_sync(k).unwrap() {
        for s in ids {
            e.note_complete_pass(&s, began).unwrap();
        }
    }
    e.link_finalize_due(k).unwrap()
}

// spec/links.md §4 (link finalized), spec/validity.md §1.4: an expired link is due for finalization on both of the sharer's
// nodes (the seed thing is the account's); both finalize concurrently without conflict. A seed
// holder whose clock lags signs a grant by its may-grant as L dated before `until`, after both removals:
// their frontiers do not cover it, so it is void at every peer, whether it arrives before or
// after the removals (until they arrive it stands: the window the removal closes); the joiner
// that redeemed while the link worked stays.
#[test]
fn until_link_backdated_grant_void() {
    let (mut lp, p) = account_two_nodes();
    let mut more = net(3, 1);
    lp.peers.append(&mut more.peers);
    let ps: Vec<Tid> = (2..5).map(|i| lp.peers[i].engine.tid()).collect();
    let (joiner, forger) = (ps[0], ps[1]);
    spread(&mut lp);
    let d = thing_of(&mut lp, 0, p);
    let until = osis_base::Time(lp.peers[0].engine.wall().0 + 3_600_000);
    let (link, keep, _) = lp.peers[0].engine.create_link(&p, &link_spec(d, Role::Read, Some(until))).unwrap();
    follow(&mut lp, &link);
    let l = osis_engine::identity::link_key_tid(&link.seed, link.k);
    spread(&mut lp);
    lp.peers[2].engine.redeem(&link, &joiner, false).unwrap();
    spread(&mut lp);
    for i in [0, 1] {
        assert!(lp.peers[i].engine.get(&keep, &ak(osis_engine::flows::LINK_SEED)).unwrap().is_some());
        assert_eq!(lp.peers[i].engine.held_links().unwrap().iter().map(|h| (h.k, h.l, h.mint_admin, h.here)).collect::<Vec<_>>(), vec![(link.k, l, p, i == 0)], "peer {i}");
        assert_eq!(finalize_due_after_pass(&mut lp.peers[i].engine, &link.k), vec![], "peer {i}: not expired yet");
    }
    assert_eq!(lp.peers[2].engine.link_finalize_due(&link.k).unwrap(), vec![], "a joiner holds no seed");
    // sealed: the seed thing is read by the sharer's nodes alone, the joiner not among them
    assert_eq!(sealed_write(&mut lp, 0, keep, "before"), BTreeSet::from([1]));
    // the link expires everywhere but at the forger
    for i in [0, 1, 2, 4] {
        lp.peers[i].clock.advance(2 * 3_600_000);
    }
    let mut removals = Vec::new();
    for i in [0, 1] {
        assert_eq!(lp.peers[i].engine.link_finalize_due(&link.k).unwrap(), vec![], "peer {i}: no pass since it expired");
        assert_eq!(finalize_due_after_pass(&mut lp.peers[i].engine, &link.k), vec![l], "peer {i}");
        let done = lp.peers[i].engine.finalize_link(&link.k, &l).unwrap();
        assert_eq!(finalize_due_after_pass(&mut lp.peers[i].engine, &link.k), vec![], "peer {i}: idempotent");
        removals.push((i, done.commits));
    }
    // the forger: L still alive by its clock, a grant dated before `until`
    let forged = lp.peers[3].engine.redeem(&link, &forger, false).unwrap().commits;
    assert!(lp.peers[3].engine.header(&forged[0]).unwrap().ts.wall_ms() < until);
    // (its clock catches up, else it parks the removals as from the future)
    lp.peers[3].clock.advance(2 * 3_600_000);
    // peer 4 gets the forged grant first, peer 2 the removals first; every peer after the
    // removals' `ts`
    lp.advance(1000);
    send_carried(&mut lp, 3, 4, &forged);
    assert!(lp.peers[4].engine.roster(&link.k).contains_key(&forger), "stands until the removal arrives");
    for (i, c) in &removals {
        send_carried(&mut lp, *i, 4, c);
        send_carried(&mut lp, *i, 2, c);
    }
    send_carried(&mut lp, 3, 2, &forged);
    spread(&mut lp);
    for i in 0..5 {
        let r = lp.peers[i].engine.roster(&link.k);
        assert!(r.contains_key(&joiner) && !r.contains_key(&forger) && !r.contains_key(&l), "peer {i}: {r:?}");
        assert_eq!(lp.peers[i].engine.core.role_now(&forger, &d), None, "peer {i}");
    }
    for i in 0..5 {
        assert_eq!(finalize_due_after_pass(&mut lp.peers[i].engine, &link.k), vec![], "peer {i}: nothing left after both removals");
    }
    // sealed: the joiner reads the target, the forger not; the seed thing went with the link's
    // end (spec/links.md §4 Finalized)
    assert_eq!(sealed_write(&mut lp, 0, d, "after"), BTreeSet::from([1, 2]));
    for i in [0, 1] {
        assert!(!lp.peers[i].engine.closure_holds(&keep), "peer {i}: the seed thing goes");
    }
}

// spec/keys.md §2 Holders for keys, spec/permissions.md §2.3 (finalize): keys read no clock: a grant past its
// `until` is no departure by itself; the node about to encrypt finalizes it, a removal with no
// frontier carrying the rotation, which is then the departure and covered.
#[test]
fn an_ended_grant_departs_by_its_finalize() {
    let (mut lp, ps) = people(2);
    let (pa, pb) = (ps[0], ps[1]);
    let t = thing_of(&mut lp, 0, pa);
    let until = osis_base::Time(lp.peers[0].engine.wall().0 + 5_000);
    lp.peers[0].engine.grant(&t, &pb, &ct::Grant { role: Role::Read, until: Some(until), may_grant: false, retain: false, floor: None }).unwrap();
    let e0 = newest_read(&lp, 0, t);
    lp.advance(10_000);
    assert!(lp.peers[0].engine.departures(&t).unwrap().is_empty(), "the clock alone departs nobody");
    assert!(lp.peers[0].engine.core.key_holders(&t).iter().any(|(m, _)| *m == pb), "a holder for keys until finalized");
    let (done, still) = lp.peers[0].engine.ensure_rotated(&t).unwrap();
    assert!(still.is_empty() && done.commits.len() == 1, "the finalize, rotating");
    let h = lp.peers[0].engine.header(&done.commits[0]).unwrap();
    assert!(h.frontier.is_none());
    assert_ne!(newest_read(&lp, 0, t), e0);
    assert!(!lp.peers[0].engine.core.key_holders(&t).iter().any(|(m, _)| *m == pb));
    let deps = lp.peers[0].engine.departures(&t).unwrap();
    assert!(deps.iter().any(|d| d.holder == pb), "{deps:?}");
    let (again, _) = lp.peers[0].engine.ensure_rotated(&t).unwrap();
    assert!(again.commits.is_empty(), "covered by the finalize's own rotation");
}

/// Alice (0) is mint admin of C, K1 and K2; K1 and K2 are writers of C; o0 (1) writes K1; late (2)
/// writes K2 (and reads K1 when `late_reads_k1`). Unless late reads K1 it never gets K1's
/// `secrets.0` parts (they travel under K1's unit only). Returns
/// (lp, c, k1, o0).
fn two_links(late_reads_k1: bool) -> (LocalPeer, Tid, Tid, Tid) {
    let (mut lp, ps) = people(3);
    let (pa, po, pl) = (ps[0], ps[1], ps[2]);
    let c = thing_of(&mut lp, 0, pa);
    let k1 = thing_of(&mut lp, 0, pa);
    let k2 = thing_of(&mut lp, 0, pa);
    for k in [k1, k2] {
        lp.peers[0].engine.set_actor(&k, true).unwrap();
        lp.peers[0].engine.grant(&c, &k, &grant_of(Role::Write)).unwrap();
        lp.refer(0, k, c);
    }
    lp.peers[0].engine.grant(&k1, &po, &grant_of(Role::Write)).unwrap();
    lp.peers[0].engine.grant(&k2, &pl, &grant_of(Role::Write)).unwrap();
    if late_reads_k1 {
        lp.peers[0].engine.grant(&k1, &pl, &grant_of(Role::Read)).unwrap();
    }
    spread(&mut lp);
    lp.advance(1000);
    (lp, c, k1, po)
}

// spec/keys.md §12 (holders: a box is stale only by M's keysets), spec/keys.md §12 Sealing:
// after alice removes o0 from K1 and rotates K1 and C, a writer of C that never read K1 knows no
// departure from C and finds C's box to K1 at K1's newest keyset: it rotates nothing.
#[test]
fn unheld_holder_judged_by_keyset() {
    let (mut lp, c, k1, po) = two_links(false);
    lp.peers[0].engine.lower(&k1, &Lowering { holder: po, new: None, retain: None }).unwrap();
    let (rot, still) = lp.peers[0].engine.ensure_rotated(&c).unwrap();
    assert!(still.is_empty() && rot.commits.len() == 1, "alice rotates C (K1 rotated with the removal)");
    spread(&mut lp);
    assert!(lp.peers[2].engine.epochs(&k1).is_none_or(|e| e.read.held().next().is_none()), "late holds no K1 secret");
    assert!(lp.peers[2].engine.departures(&c).unwrap().is_empty(), "nothing departed from C");
    let (rot, still) = lp.peers[2].engine.ensure_rotated(&c).unwrap();
    assert!(rot.commits.is_empty() && still.is_empty(), "late rotates nothing: {still:?}");
}

// spec/keys.md §13 (holders; carries no rotation), spec/keys.md §11
// (Encrypting under: an epoch boxing a holder at a blocked keyset; Seal): o0 leaves K1 by
// self-removal (no rotation). late, a reader of K1 and a writer of C through K2, may not rotate
// K1 and nothing departed from C, but C's read epoch boxes K1 at a keyset missing o0's departure:
// late rotates C once, leaving K1 out, to an epoch o0 does not hold. Its write too: late lacks
// K1's write secret, so it judges K1's write keyset by order, made before o0's departure. Alice
// rotates K1 (C, boxing no K1, has no stale box), and re-seals K1 to C.
#[test]
fn inside_member_departure_leaves_holder_out() {
    let (mut lp, c, k1, po) = two_links(true);
    lp.peers[1].engine.lower(&k1, &Lowering { holder: po, new: None, retain: None }).unwrap();
    spread(&mut lp);
    assert!(lp.peers[2].engine.departures(&c).unwrap().is_empty(), "nothing departed from C");
    let (rot, still) = lp.peers[2].engine.ensure_rotated(&c).unwrap();
    assert!(still.is_empty() && rot.commits.len() == 1, "late rotates C once: {still:?}");
    assert!(lp.peers[2].engine.ensure_rotated(&c).unwrap().0.commits.is_empty(), "and no more");
    let top = newest_read(&lp, 2, c).unwrap();
    let write = lp.peers[2].engine.epochs(&c).unwrap().write.newest_held().unwrap().0;
    spread(&mut lp);
    assert!(lp.peers[1].engine.epochs(&c).is_none_or(|e| e.read.secret(&top).is_none() && e.write.secret(&write).is_none()), "o0 does not hold C's new epochs");
    let (rot, _) = lp.peers[0].engine.ensure_rotated(&k1).unwrap();
    assert_eq!(rot.commits.len(), 1, "alice rotates K1; C boxes no K1, so nothing is stale above");
    spread(&mut lp);
    assert!(!lp.peers[0].engine.upkeep_after_pass(&c).unwrap().commits.is_empty(), "alice re-seals K1 to C");
    spread(&mut lp);
    let top = newest_read(&lp, 0, c).unwrap();
    assert!(lp.peers[2].engine.epochs(&c).is_some_and(|e| e.read.secret(&top).is_some()), "late reads C again");
    assert!(lp.peers[1].engine.epochs(&c).is_none_or(|e| e.read.secret(&top).is_none()), "o0 does not");
}

// spec/keys.md §12 Seal, Derived epochs (Freezing): a doc whose mint admin is a thing T minted with
// admin H, granted write to a holder outside T: the grant rotates its derived write epoch random
// once; the rotation boxes T symmetrically at T's epoch (no keyset of T needed, none written),
// so H's writer reads and writes the doc, and nothing more is due. Left out, the doc's write
// epoch was orphaned at that writer, whose rotation was orphaned at the admin: they rotated it
// back and forth for good.
#[test]
fn a_mint_admin_with_derived_epochs_gets_secrets_before_its_thing() {
    let (mut lp, ps) = people(3);
    let h = actor_of(&mut lp, 0, ps[0]);
    lp.peers[0].engine.grant(&h, &ps[1], &grant_of(Role::Write)).unwrap();
    let t = actor_of(&mut lp, 0, h);
    let doc = thing_of(&mut lp, 0, t);
    spread(&mut lp);
    let t_keys = lp.peers[0].engine.get(&t, &ak("keys.0")).unwrap();
    let done = lp.peers[0].engine.grant(&doc, &ps[2], &grant_of(Role::Write)).unwrap();
    // the grant itself writes the frozen read and sync keysets (spec/keys.md §3 Derived epochs, Freezing)
    let rotation = |c: &&osis_base::CommitId| lp.peers[0].engine.writes_keyset(&doc, c) && lp.peers[0].engine.header(c).is_some_and(|h| h.aspects.iter().all(|a| a.ak.as_str() != "roles.0"));
    assert_eq!(done.commits.iter().filter(rotation).count(), 1, "the derived write epoch goes random once");
    spread(&mut lp);
    assert_eq!(lp.peers[0].engine.get(&t, &ak("keys.0")).unwrap(), t_keys, "T rotates nothing");
    for i in 0..2 {
        let (done, _) = lp.peers[i].engine.ensure_rotated(&doc).unwrap();
        assert!(done.commits.is_empty(), "peer {i}: no rotation of the doc is due");
    }
    assert_eq!(sealed_write(&mut lp, 1, doc, "by H's writer"), BTreeSet::from([0, 2]), "H's writer writes the doc; its admin and reader read it");
}

// spec/sync-store.md §2 (deposit key): a party that reads only Y, a thing X holds a role on, holds
// X's public key record (its `keys.0`, spec/sync-judgement.md §2 Public key record) and no key that signs a deposit
// under X's unit; X's own reader holds one.
#[test]
fn reading_what_a_thing_holds_gives_no_deposit_key() {
    let (mut lp, ps) = people(3);
    let x = thing_of(&mut lp, 0, ps[0]);
    let y = thing_of(&mut lp, 0, ps[0]);
    lp.peers[0].engine.set_actor(&x, true).unwrap();
    lp.peers[0].engine.grant(&y, &x, &grant_of(Role::Read)).unwrap();
    lp.peers[0].engine.grant(&y, &ps[1], &grant_of(Role::Read)).unwrap();
    lp.peers[0].engine.grant(&x, &ps[2], &grant_of(Role::Read)).unwrap();
    spread(&mut lp);
    assert!(lp.peers[1].engine.get_typed(&x, &ct::KEYS).unwrap().is_some(), "peer 1 holds X's keys.0");
    let head = head_of(&mut lp, 0, &x);
    assert!(lp.peers[2].engine.head_keys(&x, &head).unwrap().deposit.is_some(), "X's reader deposits");
    assert!(lp.peers[1].engine.head_keys(&x, &head).unwrap().deposit.is_none(), "a reader of Y does not");
}

// spec/sync-store.md §2 (deposit key; removing a sync holder), §3 (Head): a removed reader holds
// no deposit key of the head its removal's rotation moves to.
#[test]
fn a_removed_reader_deposits_under_no_head_past_its_removal() {
    let (mut lp, ps) = people(2);
    let t = thing_of(&mut lp, 0, ps[0]);
    lp.peers[0].engine.grant(&t, &ps[1], &grant_of(Role::Read)).unwrap();
    spread(&mut lp);
    let before = head_of(&mut lp, 0, &t);
    assert!(lp.peers[1].engine.head_keys(&t, &before).unwrap().deposit.is_some(), "a reader deposits");
    lp.peers[0].engine.lower(&t, &Lowering { holder: ps[1], new: None, retain: None }).unwrap();
    spread(&mut lp);
    let after = head_of(&mut lp, 0, &t);
    assert_ne!(after.keys(osis_crypto::RoleKey::Deposit), before.keys(osis_crypto::RoleKey::Deposit), "the removal moves the deposit key");
    assert!(lp.peers[1].engine.head_keys(&t, &after).unwrap().deposit.is_none(), "removed: none at the head past its removal");
}

// spec/keys.md §1 (concurrent epochs): two admins removing different holders concurrently make
// concurrent read epochs; each boxes a holder the other removed, so the next node to encrypt under it
// rotates again, and that epoch covers both departures; both admins converge on it.
#[test]
fn concurrent_epochs_from_concurrent_rotations() {
    let (mut lp, ps, t) = granted(4, &[(1, Role::Admin), (2, Role::Read), (3, Role::Read)]);
    let (pc, pd) = (ps[2], ps[3]);
    lp.advance(1000);
    lp.peers[0].engine.lower(&t, &Lowering { holder: pc, new: None, retain: None }).unwrap();
    lp.peers[1].engine.lower(&t, &Lowering { holder: pd, new: None, retain: None }).unwrap();
    spread(&mut lp);
    let cur = lp.peers[0].engine.epochs(&t).unwrap().read.current();
    assert_eq!(cur.len(), 2, "{cur:?}");
    assert_eq!(cur[0].n(), cur[1].n(), "one n: each counts from the epoch it supersedes");
    assert_eq!(lp.peers[1].engine.epochs(&t).unwrap().read.current(), cur);
    assert_eq!(newest_read(&lp, 0, t), newest_read(&lp, 1, t), "ties broken alike");
    let (done, still) = lp.peers[0].engine.ensure_rotated(&t).unwrap();
    assert!(still.is_empty());
    assert_eq!(done.commits.len(), 1);
    let e3 = newest_read(&lp, 0, t).unwrap();
    assert_eq!(e3.n(), cur[0].n() + 1);
    spread(&mut lp);
    assert_eq!(lp.peers[1].engine.epochs(&t).unwrap().read.current(), vec![e3]);
    for i in [2, 3] {
        assert!(lp.peers[i].engine.epochs(&t).unwrap().read.secret(&e3).is_none(), "peer {i}");
    }
    assert!(lp.peers[1].engine.ensure_rotated(&t).unwrap().0.commits.is_empty(), "nothing left to rotate");
}

fn aks_of(lp: &LocalPeer, i: usize, c: &CommitId) -> BTreeSet<String> {
    lp.peers[i].engine.header(c).unwrap().aspects.iter().map(|a| a.ak.as_str().to_string()).collect()
}

// spec/permissions.md §2.3, spec/keys.md §13 Rotation duties: a writer leaving a doc is a self-removal: no rotation in it, the
// leaver drops what it lost; the next node that may rotate does, and the leaver's old secrets
// open nothing new.
#[test]
fn writer_leaves() {
    let (mut lp, ps, d) = granted(2, &[(1, Role::Write)]);
    let pb = ps[1];
    let done = lp.peers[1].engine.lower(&d, &Lowering { holder: pb, new: None, retain: None }).unwrap();
    assert_eq!(aks_of(&lp, 1, &done.commits[0]), BTreeSet::from(["roles.0".to_string()]));
    assert!(lp.peers[1].engine.header(&done.commits[0]).unwrap().frontier.is_none());
    // the leaver drops what it lost once its removal is held elsewhere (sync's word)
    assert!(lp.peers[1].engine.waiting_removals().contains(&done.commits[0]));
    lp.peers[1].engine.removal_done(&done.commits[0]).unwrap();
    assert!(lp.peers[1].engine.waiting_removals().is_empty());
    assert!(lp.peers[1].engine.epochs(&d).is_none_or(|e| e.read.held().next().is_none()), "dropped on leaving");
    spread(&mut lp);
    let (rot, still) = lp.peers[0].engine.ensure_rotated(&d).unwrap();
    assert!(still.is_empty() && rot.commits.len() == 1);
    let e1 = newest_read(&lp, 0, d).unwrap();
    spread(&mut lp);
    assert!(lp.peers[1].engine.epochs(&d).is_none_or(|e| e.read.secret(&e1).is_none()));
    assert!(sealed_write(&mut lp, 0, d, "after").is_empty(), "the leaver's old secrets open nothing new");
}

// spec/permissions.md §2.3, spec/keys.md §13 Rotation duties: a node removing its account from an organization (its only authority
// there comes through the account) is a self-removal; the organization's admin rotates later.
#[test]
fn node_removes_account_from_an_org() {
    let (mut lp, p, pa, _) = nodes_and_alice();
    let t = thing_of(&mut lp, 2, pa);
    lp.peers[2].engine.grant(&t, &p, &grant_of(Role::Write)).unwrap();
    spread(&mut lp);
    let done = lp.peers[1].engine.lower(&t, &Lowering { holder: p, new: None, retain: None }).unwrap();
    assert_eq!(aks_of(&lp, 1, &done.commits[0]), BTreeSet::from(["roles.0".to_string()]));
    spread(&mut lp);
    assert!(!lp.peers[2].engine.roster(&t).contains_key(&p));
    let (rot, _) = lp.peers[2].engine.ensure_rotated(&t).unwrap();
    assert_eq!(rot.commits.len(), 1);
    let e1 = newest_read(&lp, 2, t).unwrap();
    spread(&mut lp);
    for i in [0, 1] {
        assert!(lp.peers[i].engine.epochs(&t).is_none_or(|e| e.read.secret(&e1).is_none()), "node {i}");
    }
    assert!(sealed_write(&mut lp, 2, t, "after").is_empty(), "neither node reads what follows");
}

// spec/permissions.md §2.3, spec/validity.md §1: a self-removal is audited like any write. Node d1 removes
// its account P from alice's doc, unseen; d2 then removes d1 from P with a frontier that misses
// it (d1's backdated forgery, in effect): every reader drops it and P keeps its role. Had d2
// received it first, its frontier covers it and the leave stands.
#[test]
fn removed_node_backdated_leave_dropped() {
    for seen in [false, true] {
        let (mut lp, p, pa, _) = nodes_and_alice();
        let d1 = lp.peers[0].engine.tid();
        let t = thing_of(&mut lp, 2, pa);
        lp.peers[2].engine.grant(&t, &p, &grant_of(Role::Write)).unwrap();
        spread(&mut lp);
        let leave = lp.peers[0].engine.lower(&t, &Lowering { holder: p, new: None, retain: None }).unwrap();
        if seen {
            send_carried(&mut lp, 0, 1, &leave.commits);
        }
        lp.advance(1000);
        lp.peers[1].engine.lower(&p, &Lowering { holder: d1, new: None, retain: None }).unwrap();
        spread(&mut lp);
        for i in 0..3 {
            let role = lp.peers[i].engine.roster(&t).get(&p).map(|e| e.role);
            assert_eq!(role, if seen { None } else { Some(Role::Write) }, "seen {seen}, peer {i}");
        }
    }
}

// spec/keys.md §10: departures are also read from state (a box at a current epoch its holder no
// longer may hold): after a reader's self-removal, the next node that may rotate does.
#[test]
fn reader_leaves_then_rotation() {
    let (mut lp, ps, t) = granted(3, &[(1, Role::Admin), (2, Role::Read)]);
    let pc = ps[2];
    lp.peers[2].engine.lower(&t, &Lowering { holder: pc, new: None, retain: None }).unwrap();
    spread(&mut lp);
    let done = lp.peers[0].engine.ensure_rotated(&t).unwrap().0;
    assert_eq!(done.commits.len(), 1, "the rotation");
    let e1 = newest_read(&lp, 0, t).unwrap();
    spread(&mut lp);
    assert!(lp.peers[2].engine.epochs(&t).is_none_or(|e| e.read.secret(&e1).is_none()));
    assert!(lp.peers[1].engine.ensure_rotated(&t).unwrap().0.commits.is_empty(), "nothing left");
    assert_eq!(sealed_write(&mut lp, 0, t, "after"), BTreeSet::from([1]), "carol reads nothing new");
}

// spec/keys.md §2 (who rotates): a write-link redemption boxes K under the cascade run
// with L's authority: L rotates away a joiner's departure, signing as L.
#[test]
fn write_link_rotates_as_author() {
    let (mut lp, ps) = people(3);
    let (pa, ps1, ps2) = (ps[0], ps[1], ps[2]);
    let d = thing_of(&mut lp, 0, pa);
    let (link, _, _) = lp.peers[0].engine.create_link(&pa, &link_spec(d, Role::Write, None)).unwrap();
    follow(&mut lp, &link);
    spread(&mut lp);
    lp.peers[1].engine.redeem(&link, &ps1, false).unwrap();
    spread(&mut lp);
    // its join held elsewhere: it follows the link no more
    lp.peers[1].engine.unfollow_link(&link.k);
    lp.peers[1].engine.lower(&link.k, &Lowering { holder: ps1, new: None, retain: None }).unwrap();
    spread(&mut lp);
    let e0 = newest_read(&lp, 0, link.k).unwrap();
    let done = lp.peers[2].engine.redeem(&link, &ps2, false).unwrap();
    let l = osis_engine::identity::link_key_tid(&link.seed, link.k);
    assert_eq!(done.commits.len(), 3, "L's rotation, D's (its box to K that made stale), then the grant");
    assert_eq!(lp.peers[2].engine.header(&done.commits[0]).unwrap().author, l);
    let e1 = newest_read(&lp, 2, link.k).unwrap();
    assert_ne!(e0, e1);
    spread(&mut lp);
    assert_eq!(lp.peers[2].engine.role_on(&d).unwrap(), Some(Role::Write));
    assert!(lp.peers[1].engine.epochs(&link.k).is_none_or(|e| e.read.secret(&e1).is_none()));
    assert_eq!(sealed_write(&mut lp, 0, d, "after"), BTreeSet::from([2]), "the removed joiner reads nothing new");
}

// spec/keys.md §10 (covers by names), spec/permissions.md §2.3 (finalize). A node granted write
// with `until` while another admin rotated write only (a lowering it had not seen with the grant)
// keeps its box at the current read epoch. Once `until` passes, the next writer finalizes the
// grant before encrypting, rotating read, and the node thing holds none of it.
#[test]
fn raced_grant_read_box_after_until() {
    let (mut lp, ps) = people(4);
    let (pa, pb, pc) = (ps[0], ps[1], ps[2]);
    let n3 = lp.peers[3].engine.tid();
    let t = thing_of(&mut lp, 0, pa);
    lp.peers[0].engine.grant(&t, &pb, &grant_of(Role::Admin)).unwrap();
    lp.peers[0].engine.grant(&t, &pc, &grant_of(Role::Write)).unwrap();
    spread(&mut lp);
    lp.advance(1000);
    let until = osis_base::Time(lp.peers[0].engine.wall().0 + 3_600_000);
    lp.peers[0].engine.grant(&t, &n3, &ct::Grant { role: Role::Write, until: Some(until), may_grant: false, retain: false, floor: None }).unwrap();
    lp.peers[1].engine.lower(&t, &Lowering { holder: pc, new: Some(grant_of(Role::Read)), retain: None }).unwrap();
    spread(&mut lp);
    let r0 = newest_read(&lp, 1, t).unwrap();
    assert!(!lp.peers[3].engine.epochs(&t).unwrap().read.reading_secret(&r0).is_none(), "the node thing holds the read epoch");
    lp.advance(2 * 3_600_000);
    let (done, still) = lp.peers[1].engine.ensure_rotated(&t).unwrap();
    assert!(still.is_empty());
    let r1 = newest_read(&lp, 1, t).unwrap();
    assert_ne!(r0, r1, "read rotated: {done:?}");
    spread(&mut lp);
    assert!(lp.peers[3].engine.epochs(&t).unwrap().read.reading_secret(&r1).is_none(), "the departed node thing is out");
}

// spec/commits.md §3 (shared key commit form): a link key, usable from several nodes, signs
// its redemption in commit form.
#[test]
fn link_key_writes_commit_form() {
    let (mut lp, ps) = people(2);
    let (pa, ps1) = (ps[0], ps[1]);
    let d = thing_of(&mut lp, 0, pa);
    let (link, _, _) = lp.peers[0].engine.create_link(&pa, &link_spec(d, Role::Write, None)).unwrap();
    follow(&mut lp, &link);
    sync(&mut lp, 0, 1);
    let done = lp.peers[1].engine.redeem(&link, &ps1, true).unwrap();
    let l = osis_engine::identity::link_key_tid(&link.seed, link.k);
    let by_l: Vec<CommitId> = done.commits.iter().copied().filter(|c| lp.peers[1].engine.header(c).unwrap().author == l).collect();
    assert!(!by_l.is_empty());
    for c in by_l {
        assert_eq!(lp.peers[1].engine.header(&c).unwrap().form, osis_commit::Form::Commit);
    }
}

// spec/validity.md §1.7 Frontier; spec/data-model.md §6: a lowering's frontier above `CHUNK_THRESHOLD`
// goes by link; a node holding the lowering waits for the frontier's blobs, then judges the
// lowered writer's covered writes by it (valid, not dropped as by an empty frontier), holding
// one copy of its IDs.
#[test]
fn linked_frontier() {
    let mut lp = net(3, 0);
    let t = new_shared(&mut lp, 0);
    let x = lp.peers[1].engine.tid();
    set_grant(&mut lp.peers[0].engine, t, x, Some(grant(Role::Write)), None);
    sync(&mut lp, 0, 1);
    add_tag(&mut lp, 1, t, "by x");
    sync(&mut lp, 1, 0);
    let by_x = lp.peers[0].engine.commit_ids().into_iter().find(|c| lp.peers[0].engine.header(c).is_some_and(|h| h.author == x && h.aspects.iter().any(|a| a.ak.as_str() == "t:tags.0"))).unwrap();
    // the frontier lists x's write, padded past the threshold
    let mut commits = BTreeSet::from([by_x]);
    for i in 0..4000u32 {
        let b = i.to_be_bytes();
        commits.insert(osis_base::CommitId([b[0], b[1], b[2], b[3], 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7, 7]));
    }
    let frontier = ct::Frontier { commits };
    assert!(osis_base::encode(&osis_schema::Codec::to_value(&frontier)).len() > osis_base::format::CHUNK_THRESHOLD);
    let lowering = set_grant(&mut lp.peers[0].engine, t, x, None, Some(frontier));
    assert!(lp.peers[0].engine.header(&lowering).unwrap().links.frontier.is_some(), "the header frontier goes by link");
    // peer 2: what its units carry but the lowering; then the lowering without its blobs
    for pk in crate::common::packages_to(&mut lp, 0, 2).into_iter().filter(|p| p.id != lowering) {
        lp.deliver(2, &pk).unwrap();
    }
    let pk = lp.peers[0].engine.package(&lowering).unwrap().unwrap();
    assert!(!pk.blobs.is_empty());
    let before = lp.peers[2].engine.roster(&t);
    assert!(before.contains_key(&x));
    lp.peers[2].receive(&pk.bytes, Vec::new()).unwrap();
    assert_eq!(lp.peers[2].engine.pending(), vec![(lowering, osis_engine::Reason::WaitBlobs)]);
    assert_eq!(lp.peers[2].engine.roster(&t), before, "out of the walk while its frontier is away");
    lp.deliver(2, &pk).unwrap();
    assert!(lp.peers[2].engine.pending().is_empty());
    assert_eq!(lp.peers[2].engine.roster(&t), lp.peers[0].engine.roster(&t));
    assert_eq!(tags(&mut lp, 2, t), BTreeSet::from(["by x".to_string()]), "x's covered write stands");
    // notes/decode-bounds.md: the frontier is read straight into its IDs and held once, the
    // header's shared with what judges it (32 B an ID against 34 sent)
    let ids = lp.peers[2].engine.header(&lowering).unwrap().frontier.clone().unwrap();
    let judged = lp.peers[2].engine.core.ix.commits.get(&lowering).unwrap().view.frontier.clone().unwrap();
    assert!(ids.len() == 4001 && std::sync::Arc::ptr_eq(&ids, &judged.ids()), "one copy of the frontier");
}

/// A role commit by a made-up node (its chain unknown everywhere, so held pending forever)
/// writing `secrets` as `secrets.0` on `t`.
fn stranger_secrets(lp: &mut LocalPeer, t: Tid, secrets: &ct::Secrets) -> Vec<u8> {
    use osis_schema::Codec;
    let key = osis_crypto::signing_key(&osis_crypto::Secret32::from_bytes([0x55; 32]));
    let author = Tid::from_bytes([0x77; 15]);
    let ts = osis_base::Ts::make(lp.peers[0].engine.wall(), 0).unwrap();
    let a = ak("secrets.0");
    let mut cb = osis_commit::CommitBuilder::new(osis_commit::Kind::Role, ts, author, osis_commit::Path::default(), osis_commit::Form::Commit);
    let mut aw = crate::common::forged_write(&cb, t, &a, 1, &secrets.to_value());
    aw.purge_by = osis_commit::retention::write_purge_by(a.as_str(), None, None).unwrap();
    cb.aspects.push(aw);
    let held = crate::common::held_secrets(lp, &[t]);
    crate::common::seal_with(&key, cb, &held).unwrap().encode()
}

// spec/keys.md §1 (Rotation), §9 (Reading-only secrets): a rotation's n is 1 + the greatest n it supersedes; a pending commit's
// secrets are kept for reading only: a stranger's pending commit boxing alice's account at the top
// of the int range, plus a hundred unopenable boxes at huge epochs, neither grows alice's
// epoch records nor stops her removing bob (the removal's rotation counts up from her own
// established epoch), across a restart.
#[test]
fn planted_epoch_blocks_no_removal() {
    let (mut lp, ps, d) = granted(2, &[(1, Role::Read)]);
    let (pa, pb) = (ps[0], ps[1]);
    let before = lp.peers[0].engine.epochs(&d).unwrap();
    let n0 = before.read.newest().unwrap().n();
    // an openable box to pa at the top, and unopenable ones (keyed to bob) at huge epochs
    let top_secret = osis_crypto::Secret32::from_bytes([0xee; 32]);
    let top = osis_crypto::Epoch::derive(&d, Role::Read, i64::MAX as u64, &top_secret).unwrap();
    let mut v = osis_keys::ThingEpochs::default();
    v.read.set_secret(top, top_secret);
    v.read.set_established(top, osis_keys::Provenance::Fixed);
    let rc = osis_keys::Recipient { holder: pa, role: Role::Admin, keys: osis_keys::HolderKeys::from_keys(&lp.peers[0].engine.get_typed(&pa, &ct::KEYS).unwrap().unwrap()).unwrap(), floor: 0 };
    let w = osis_keys::box_holder(&d, &v, &osis_keys::HistoryBoxes::new(), &rc, &BTreeSet::from([Role::Read]), &mut osis_crypto::SeededRng::from_u64(5)).unwrap().unwrap();
    let mut s = ct::Secrets::default();
    w.apply(&mut s);
    let junk = ct::SecretBox::Symmetric(ct::SymmetricBox { epoch: osis_keys::aspects::to_schema(&top), wrap: vec![0; 49] });
    for i in 0..100u64 {
        let e = osis_crypto::Epoch::new(i64::MAX as u64 - 1 - i, [2; 32]).unwrap();
        s.boxes.insert(osis_keys::aspects::box_key(pb, Role::Read, &e), junk.clone());
    }
    let forged = stranger_secrets(&mut lp, d, &s);
    lp.peers[0].receive(&forged, Vec::new()).unwrap();
    let held = lp.peers[0].engine.epochs(&d).unwrap();
    assert!(held.read.is_reading_only(&top), "the openable box: reading-only");
    assert_eq!(held.read.epochs().count(), before.read.epochs().count() + 1, "no entry for the unopenable boxes");
    let done = lp.peers[0].engine.lower(&d, &Lowering { holder: pb, new: None, retain: None }).unwrap();
    assert!(!done.commits.is_empty());
    let after = lp.peers[0].engine.epochs(&d).unwrap();
    assert_eq!(after.read.newest().unwrap().n(), n0 + 1);
    assert!(!lp.peers[0].engine.roster(&d).contains_key(&pb));
    lp.peers[0].restart(5231).unwrap();
    let after = lp.peers[0].engine.epochs(&d).unwrap();
    assert_eq!(after.read.newest().unwrap().n(), n0 + 1);
    assert!(after.read.epochs().all(|(e, _)| e.n() <= n0 + 1 || *e == top));
}

// spec/sync-judgement.md §4 (The log), spec/keys.md §9 (Reading-only secrets): a stranger's
// pending commit boxes alice d's current read secret at another epoch, reading-only. A wrap
// alice makes under her current epoch opens under both and stays a wrap for d's unit: else her
// every log of a body there would be no log, and logged again without end.
#[test]
fn a_current_secret_boxed_at_another_epoch_leaves_wraps_under_it_standing() {
    let (mut lp, ps, d) = granted(2, &[(1, Role::Read)]);
    let pa = ps[0];
    let held = lp.peers[0].engine.epochs(&d).unwrap();
    let cur = held.read.newest().unwrap();
    let secret = held.read.secret(&cur).unwrap().secret().clone();
    let alias = osis_crypto::Epoch::derive(&d, Role::Read, cur.n() + 7, &secret).unwrap();
    let mut v = osis_keys::ThingEpochs::default();
    v.read.set_secret(alias, secret.clone());
    v.read.set_established(alias, osis_keys::Provenance::Fixed);
    let rc = osis_keys::Recipient { holder: pa, role: Role::Admin, keys: osis_keys::HolderKeys::from_keys(&lp.peers[0].engine.get_typed(&pa, &ct::KEYS).unwrap().unwrap()).unwrap(), floor: 0 };
    let w = osis_keys::box_holder(&d, &v, &osis_keys::HistoryBoxes::new(), &rc, &BTreeSet::from([Role::Read]), &mut osis_crypto::SeededRng::from_u64(5)).unwrap().unwrap();
    let mut s = ct::Secrets::default();
    w.apply(&mut s);
    let forged = stranger_secrets(&mut lp, d, &s);
    lp.peers[0].receive(&forged, Vec::new()).unwrap();
    assert!(lp.peers[0].engine.epochs(&d).unwrap().read.is_reading_only(&alias), "the alias: reading-only");
    let b = osis_base::BlobId([9; 32]);
    let wrap = osis_crypto::wrap(&secret, &b, &osis_crypto::Secret32::from_bytes([3; 32]), 0).unwrap();
    assert!(lp.peers[0].engine.wrap_for(&osis_engine::sync::Unit::thing(d), &b, &wrap).unwrap(), "a wrap under the current epoch is one for d");
}

// spec/keys.md §9 (Reading-only secrets: they prove opens to fetch), spec/sync-opens.md §6: a
// sync secret held for reading only, at an epoch older than the head, is one of the node's
// credentials of the thing's unit, signing no deposit; a peer serves its proof that epoch's
// superseding entries (notes/never-held.md rule 1 rests on it).
#[test]
fn a_reading_only_sync_secret_proves_an_open() {
    let (mut lp, ps, d) = granted(2, &[(1, Role::Read)]);
    let pa = ps[0];
    let old = osis_crypto::Secret32::from_bytes([0xab; 32]);
    let e = osis_crypto::Epoch::derive(&d, Role::Sync, 0, &old).unwrap();
    let mut v = osis_keys::ThingEpochs::default();
    v.sync.set_secret(e, old);
    v.sync.set_established(e, osis_keys::Provenance::Fixed);
    let rc = osis_keys::Recipient { holder: pa, role: Role::Admin, keys: osis_keys::HolderKeys::from_keys(&lp.peers[0].engine.get_typed(&pa, &ct::KEYS).unwrap().unwrap()).unwrap(), floor: 0 };
    let w = osis_keys::box_holder(&d, &v, &osis_keys::HistoryBoxes::new(), &rc, &BTreeSet::from([Role::Sync]), &mut osis_crypto::SeededRng::from_u64(5)).unwrap().unwrap();
    let mut s = ct::Secrets::default();
    w.apply(&mut s);
    let forged = stranger_secrets(&mut lp, d, &s);
    lp.peers[0].receive(&forged, Vec::new()).unwrap();
    assert!(lp.peers[0].engine.epochs(&d).unwrap().sync.is_reading_only(&e), "reading-only");
    let c = lp.peers[0].engine.read_credentials(&osis_engine::sync::Unit::thing(d)).unwrap().unwrap();
    let held = c.held.iter().find(|h| h.epoch == e).expect("its proof among the credentials");
    assert!(held.deposit.is_none(), "it signs no deposit");
    assert_eq!(lp.peers[0].engine.credential_epoch(&osis_engine::sync::Unit::thing(d), Some(&held.sync_pk), None).unwrap(), Some((Role::Sync, e)), "an open by it is outdated at its epoch");
}

// spec/validity.md §1.7 Frontier (commit IDs only, never counters): a lowerer lists C's held
// edit by its commit ID, whatever thing it is under.
#[test]
fn frontier_lists_commit_ids() {
    let (mut lp, _, t) = granted(3, &[(2, Role::Write)]);
    let before = ids(&lp, 2);
    add_tag(&mut lp, 2, t, "c");
    let e = new_ids(&lp, 2, &before);
    spread(&mut lp);
    let nc = lp.peers[2].engine.tid();
    let scope = osis_engine::LoweringScope { roles: [(nc, [t].into())].into(), content: [(nc, [t].into())].into() };
    let now = lp.peers[0].engine.wall();
    let f = lp.peers[0].engine.frontier(&scope, now).unwrap();
    assert!(!e.is_empty() && e.iter().all(|c| f.commits.contains(c)), "by ID: {f:?}");
}

// spec/validity.md §1.7 (frontier; a commit is listed whether a still holds its body, dropped it or compacted it), spec/history.md §2 (each replaced one with a keep at least (§4) of `ROLE_KEEP` after replaced): M leaves t twice
// by self-removal, and admin X rotates t after each. Alice snapshots `secrets.0` and `keys.0`,
// covering both rotations. Removing X, she lists X's first rotation (its keysets replaced inside
// `ROLE_KEEP`), so it stays valid; the second, live and covered, is left out.
#[test]
fn rotation_within_role_keep_listed() {
    let (mut lp, ps) = people(3);
    let (pa, px, pm) = (ps[0], ps[1], ps[2]);
    let t = thing_of(&mut lp, 0, pa);
    lp.peers[0].engine.grant(&t, &px, &grant_of(Role::Admin)).unwrap();
    let mut rotations = Vec::new();
    for _ in 0..2 {
        lp.peers[0].engine.grant(&t, &pm, &grant_of(Role::Read)).unwrap();
        spread(&mut lp);
        lp.advance(1_000);
        lp.peers[2].engine.lower(&t, &Lowering { holder: pm, new: None, retain: None }).unwrap();
        spread(&mut lp);
        lp.advance(1_000);
        let (rot, still) = lp.peers[1].engine.ensure_rotated(&t).unwrap();
        assert!(still.is_empty() && rot.commits.len() == 1);
        assert_eq!(aks_of(&lp, 1, &rot.commits[0]), BTreeSet::from(["keys.0".to_string(), "secrets.0".to_string()]));
        rotations.push(rot.commits[0]);
        spread(&mut lp);
        lp.advance(1_000);
    }
    let keys = ak("keys.0");
    let snaps = [lp.peers[0].engine.snapshot(&t, &ak("secrets.0")).unwrap().unwrap(), lp.peers[0].engine.snapshot(&t, &keys).unwrap().unwrap()];
    for (s, a) in snaps.iter().zip(["secrets.0", "keys.0"]) {
        for r in &rotations {
            assert_eq!(lp.peers[0].engine.covered(s, r, &t, &ak(a)).unwrap(), Some(true), "{a}");
        }
    }
    lp.advance(1_000);
    let x = lp.peers[1].engine.tid();
    let things = BTreeSet::from([t]);
    let scope = osis_engine::LoweringScope { roles: [(x, things.clone())].into(), content: [(x, things)].into() };
    let now = lp.peers[0].engine.wall();
    let f = lp.peers[0].engine.frontier(&scope, now).unwrap();
    assert!(f.commits.contains(&rotations[0]), "a rotation replaced inside ROLE_KEEP is listed");
    assert!(f.commits.contains(&rotations[1]), "the live covered rotation is listed too");
    lp.peers[0].engine.lower(&t, &Lowering { holder: px, new: None, retain: None }).unwrap();
    assert!(!lp.peers[0].engine.roster(&t).contains_key(&px));
    assert_eq!(lp.peers[0].engine.body_valid(&rotations[0], &t, &keys), Some(true));
}

/// Peers 0 (admin, mint admin) and the accounts `ps`; `d` of account 0 with account 1 (the vandal) and
/// account 2 writers; account 1's node rotates read and write of `d` boxing account 1 alone (a
/// lockout: nobody else holds a current secret), `times` times. Returns `d`, the epoch before
/// and the vandal's rotation commits.
fn locked_out(lp: &mut LocalPeer, ps: &[Tid], times: usize) -> (Tid, osis_crypto::Epoch, Vec<CommitId>) {
    let d = thing_of(lp, 0, ps[0]);
    for p in &ps[1..] {
        lp.peers[0].engine.grant(&d, p, &grant_of(Role::Write)).unwrap();
    }
    spread(lp);
    let e0 = newest_read(lp, 0, d).unwrap();
    let rv: Vec<CommitId> = (0..times).map(|_| lp.peers[1].engine.rotate_boxing_only(&[d], &[Role::Read, Role::Write], &[ps[1]]).unwrap().unwrap()).collect();
    (d, e0, rv)
}

/// `people(n)` with `locked_out` over its first `members` accounts, `times` rotations: the peers,
/// the accounts and what `locked_out` returns. Built once per parameters (`LocalPeer::cached`).
fn lockout(n: usize, members: usize, times: usize) -> (LocalPeer, Vec<Tid>, Tid, osis_crypto::Epoch, Vec<CommitId>) {
    let (lp, (ps, d, e0, rv)) = LocalPeer::cached(&format!("flows::lockout/{n}/{members}/{times}"), || {
        let (mut lp, ps) = people(n);
        let (d, e0, rv) = locked_out(&mut lp, &ps[..members], times);
        (lp, (ps, d, e0, rv))
    });
    (lp, ps, d, e0, rv)
}

fn remove(holder: Tid) -> Lowering {
    Lowering { holder, new: None, retain: None }
}

/// The admin's removal of `holder` on `d` (its frontier lists every rotation of it received)
/// and the epochs it superseded: `d`'s current read epoch at peer 0 after it.
fn recovered(lp: &mut LocalPeer, d: Tid, holder: Tid) -> osis_crypto::Epoch {
    lp.peers[0].engine.lower(&d, &remove(holder)).unwrap();
    let cur = lp.peers[0].engine.epochs(&d).unwrap().read.current();
    assert_eq!(cur.len(), 1, "the re-key's epoch alone is current");
    assert_eq!(newest_read(lp, 0, d), Some(cur[0]), "and held");
    cur[0]
}

// spec/keys.md §4 (rotating needs only the role to rotate), §11 (an epoch e of a holder whose secret the node lacks), spec/keys.md §13 Rotation duties: a writer rotates `d` to
// itself; no other node holds a current secret. The admin removes it like any holder: the
// frontier lists the rotation, which stays valid; the removal's rotation lists the vandal's
// epoch, superseding it unread, and carries the epoch before in its history box. The other
// member reads and writes again and the vandal reads nothing new.
#[test]
fn writer_rotating_to_itself_recovered() {
    let (mut lp, ps, d, e0, rv) = lockout(3, 3, 1);
    // units carry the rotation wrapped under e0: everyone opens it
    spread_sealed_quiet(&mut lp);
    assert_eq!(newest_read(&lp, 0, d), None, "the admin is locked out");
    assert_eq!(newest_read(&lp, 2, d), None, "the member is locked out");
    let ev = lp.peers[0].engine.epochs(&d).unwrap().read.current()[0];
    assert!(sealed_write(&mut lp, 1, d, "vandal").is_empty(), "nobody reads the vandal's epoch");
    let e1 = recovered(&mut lp, d, ps[1]);
    let c = lp.peers[0].engine.commit_ids().into_iter().last().unwrap();
    assert!(lp.peers[0].engine.header(&c).unwrap().frontier.as_ref().unwrap().contains(&rv[0]), "the frontier lists the rotation");
    assert_eq!(e1.n(), ev.n() + 1, "rotated above the vandal's epoch");
    assert!(e1.n() == e0.n() + 2);
    spread_sealed(&mut lp);
    for i in 0..3 {
        assert_eq!(lp.peers[i].engine.body_valid(&rv[0], &d, &ak("secrets.0")), Some(true), "peer {i}: the vandal's rotation stays valid");
        assert_eq!(lp.peers[i].engine.epochs(&d).unwrap().read.current(), vec![e1], "peer {i}: its epoch superseded");
    }
    assert_eq!(newest_read(&lp, 2, d), Some(e1), "the member holds the new epoch");
    assert_eq!(lp.peers[1].engine.role_on(&d).unwrap(), None, "the vandal is out");
    assert!(lp.peers[1].engine.epochs(&d).is_none_or(|e| e.read.reading_secret(&e1).is_none()), "and not boxed");
    assert_eq!(sealed_write(&mut lp, 0, d, "after"), BTreeSet::from([2]));
    assert_eq!(sealed_write(&mut lp, 2, d, "member"), BTreeSet::from([0]));
}

// spec/keys.md §13 (Before encrypting, stranded): a writer rotates `d` to itself; the admin and
// the member, stranded, each rotate at their next step, before anyone writes or removes it, and
// read each other's writes again (notes/keys.md, Lockouts; failed: both stayed locked out until
// the admin removed the vandal).
#[test]
fn writer_rotating_to_itself_healed_by_the_stranded() {
    let (mut lp, _, d, _, _) = lockout(3, 3, 1);
    spread_sealed(&mut lp);
    for i in [0, 2] {
        assert!(newest_read(&lp, i, d).is_some(), "peer {i} still stranded");
    }
    assert_eq!(sealed_write(&mut lp, 0, d, "admin"), BTreeSet::from([1, 2]));
    assert_eq!(sealed_write(&mut lp, 2, d, "member"), BTreeSet::from([0, 1]));
}

// spec/keys.md §13 (Before encrypting: stranded), §11 (Writing): account 2, left unboxed at
// D's current epoch by account 1's rotation boxing itself alone, writes D through holder H and its
// own thing O in one commit: it rotates D's read first, so the write names an epoch it holds
// (failed: refused, `Permission`, until another holder re-sealed it). The commit states the split
// form: a write is never refused or split for its paths (notes/path-form.md).
#[test]
fn a_writer_left_unboxed_rotates_first_then_writes_through_different_holders_in_one_commit() {
    let (mut lp, ps) = people(3);
    let (d, h) = (thing_of(&mut lp, 0, ps[0]), thing_of(&mut lp, 0, ps[0]));
    let o = thing_of(&mut lp, 2, ps[2]);
    lp.peers[0].engine.grant(&d, &ps[1], &grant_of(Role::Write)).unwrap();
    lp.peers[0].engine.grant(&h, &ps[2], &grant_of(Role::Write)).unwrap();
    lp.peers[0].engine.set_actor(&h, true).unwrap();
    lp.peers[0].engine.grant(&d, &h, &grant_of(Role::Write)).unwrap();
    lp.refer(0, h, d);
    spread(&mut lp);
    lp.peers[1].engine.rotate_boxing_only(&[d], &[Role::Read, Role::Write], &[ps[1]]).unwrap().unwrap();
    // to account 2 alone: the admin, finding the epoch leaves holders out with nothing recorded,
    // would re-key first (spec/keys.md §11)
    lp.know_all().unwrap();
    let ids = lp.peers[1].engine.commit_ids();
    let pks = lp.sealed(1, &ids).unwrap();
    lp.deliver_sealed(2, &pks).unwrap();
    assert_eq!(newest_read(&lp, 2, d), None, "account 2 is left unboxed at D's current epoch");
    let old = newest_read(&lp, 1, d).unwrap();
    let mut m = Mutation::new();
    m.set(d, &REG, &s("on d")).unwrap();
    m.set(o, &REG, &s("on o")).unwrap();
    let c = lp.peers[2].commit(m).unwrap().unwrap();
    let new = newest_read(&lp, 2, d).expect("account 2 rotated D's read");
    assert!(new.n() > old.n(), "its epoch supersedes the one it lacked");
    let h2 = lp.peers[2].engine.header(&c).unwrap();
    assert!(h2.is_split());
    assert_eq!(h2.epoch_of(&d).map(|e| e.epoch), Some(new), "the write names the epoch it seals under");
    assert_eq!(lp.peers[2].engine.get(&d, &ak("t:reg.0")).unwrap(), Some(s("on d")));
    spread_sealed(&mut lp);
    for i in [0, 1] {
        assert_eq!(lp.peers[i].engine.get(&d, &ak("t:reg.0")).unwrap(), Some(s("on d")), "peer {i} reads the write");
    }
}

// spec/keys.md §11 (Writing): writer B learns reader C's self-removal, which carries no rotation;
// B's ephemeral write rotates first, as a durable one does, and names the new epoch (failed:
// refused with `Permission` until something durable rotated, the memory commit writing no
// rotation).
#[test]
fn an_ephemeral_write_with_a_rotation_due_rotates_first() {
    let (mut lp, ps, d) = granted(3, &[(1, Role::Write), (2, Role::Read)]);
    lp.peers[2].engine.lower(&d, &Lowering { holder: ps[2], new: None, retain: None }).unwrap();
    lp.sync(2, 1).unwrap();
    let old = newest_read(&lp, 1, d);
    let mut m = Mutation::new();
    m.op(d, &ak("t:emap+.0"), osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(s("k"))], op: osis_crdt::Op::Set(s("v")) }).unwrap();
    let w = lp.peers[1].engine.write(m).unwrap().unwrap();
    let new = newest_read(&lp, 1, d);
    assert_ne!(new, old, "B rotated D");
    assert_eq!(lp.peers[1].engine.header(&w.id).unwrap().epoch_of(&d).map(|e| e.epoch), new, "the write names the new epoch");
}

// spec/keys.md §4 (rotating needs only the role to rotate), spec/keys.md §13 Rotation duties: two writers each
// rotate `d` from the same epoch boxing only themselves. Removing either rotates at once over
// both concurrent epochs, boxing the kept writer; removing the second rotates again. Either order; neither
// vandal reads the last epoch.
#[test]
fn two_writer_lockout_recovered() {
    for (first, second) in [(1, 2), (2, 1)] {
        let (mut lp, ps, d, e0, _) = lockout(4, 4, 0);
        let rv: Vec<CommitId> = [1, 2].iter().map(|&i| lp.peers[i].engine.rotate_boxing_only(&[d], &[Role::Read, Role::Write], &[ps[i]]).unwrap().unwrap()).collect();
        // the vandals never see each other's epoch (each would merge the other's at once)
        for (i, c) in rv.iter().enumerate() {
            let p = lp.peers[i + 1].engine.package(c).unwrap().unwrap();
            lp.deliver(0, &p).unwrap();
            lp.deliver(3, &p).unwrap();
        }
        assert_eq!(newest_read(&lp, 0, d), None, "the admin is locked out");
        let cur = lp.peers[0].engine.epochs(&d).unwrap().read.current();
        assert_eq!(cur.len(), 2, "two concurrent epochs after e0");
        let e1 = recovered(&mut lp, d, ps[first]);
        assert_eq!(e1.n(), e0.n() + 2, "above both concurrent epochs");
        assert!(!lp.peers[0].engine.roster(&d).contains_key(&ps[first]), "{first}: removed");
        spread_sealed(&mut lp);
        assert_eq!(newest_read(&lp, second, d), Some(e1), "the kept writer is boxed");
        let e2 = recovered(&mut lp, d, ps[second]);
        assert_eq!(e2.n(), e1.n() + 1);
        spread_sealed(&mut lp);
        for i in [0, 3] {
            assert_eq!(lp.peers[i].engine.epochs(&d).unwrap().read.current(), vec![e2], "peer {i}");
            for c in &rv {
                assert_eq!(lp.peers[i].engine.body_valid(c, &d, &ak("secrets.0")), Some(true), "peer {i}: listed, valid");
            }
            assert!(!lp.peers[i].engine.roster(&d).keys().any(|k| *k == ps[1] || *k == ps[2]), "peer {i}: both out");
        }
        assert_eq!(newest_read(&lp, 3, d), Some(e2), "the member holds the last epoch");
        for i in [1, 2] {
            assert!(lp.peers[i].engine.epochs(&d).is_none_or(|e| e.read.reading_secret(&e2).is_none()), "vandal {i} not boxed");
        }
        assert_eq!(sealed_write(&mut lp, 3, d, "member"), BTreeSet::from([0]));
    }
}

// spec/keys.md §4 (rotating needs only the role to rotate), §11 (an epoch e of a holder whose
// secret the node lacks),
// §11 (encrypt under covering epoch): the vandal rotates to itself, then leaves. Its leaving carries no rotation; the
// admin, lacking every current secret, finds its departure uncovered and rotates before its
// next write, superseding the vandal's epoch unread. Nobody else need act.
#[test]
fn vandal_that_left_recovered_by_due_rotation() {
    let (mut lp, ps, d, _, _) = lockout(4, 4, 1);
    spread_sealed_quiet(&mut lp);
    let ev = lp.peers[0].engine.epochs(&d).unwrap().read.current()[0];
    lp.peers[1].engine.lower(&d, &remove(ps[1])).unwrap();
    // sealed under the vandal's epoch its leaving reaches nobody: plain packages stand in
    spread(&mut lp);
    assert_eq!(newest_read(&lp, 0, d), None, "the admin is locked out");
    let (done, still) = lp.peers[0].engine.ensure_rotated(&d).unwrap();
    assert_eq!(done.commits.len(), 1, "the admin's due rotation: {:?}", done.commits);
    assert!(still.is_empty(), "{still:?}");
    let e1 = newest_read(&lp, 0, d).unwrap();
    assert_eq!(e1.n(), ev.n() + 1, "above the vandal's epoch");
    assert_eq!(lp.peers[0].engine.epochs(&d).unwrap().read.current(), vec![e1]);
    let c = put(&mut lp, 0, d, &REG, &s("after"));
    assert!(!lp.sealed(0, &[c]).unwrap().is_empty(), "the write is sealed under d");
    spread_sealed(&mut lp);
    assert_eq!(newest_read(&lp, 2, d), Some(e1));
    assert!(lp.peers[1].engine.epochs(&d).is_none_or(|e| e.read.reading_secret(&e1).is_none()), "the vandal reads nothing after");
    assert_eq!(sealed_write(&mut lp, 0, d, "again"), BTreeSet::from([2, 3]));
}

// spec/keys.md §4 (rotating needs only the role to rotate), §7 (History box), spec/keys.md §13 Rotation duties: the vandal
// rotates to itself while an honest writer's concurrent rotation misses the admin; the admin
// holds both. Removing the vandal rotates over both epochs, the honest one unread; the honest
// writer, boxed, adds its epoch to the re-key's history after a pass, so the admin and the
// member read what went under it.
#[test]
fn lockout_beside_kept_writer_superseded_history_added() {
    let (mut lp, ps, d, _, _) = lockout(4, 4, 0);
    let rv = lp.peers[1].engine.rotate_boxing_only(&[d], &[Role::Read, Role::Write], &[ps[1]]).unwrap().unwrap();
    let rh = lp.peers[2].engine.rotate_boxing_only(&[d], &[Role::Read, Role::Write], &[ps[1], ps[2], ps[3]]).unwrap().unwrap();
    for (from, c) in [(1, rv), (2, rh)] {
        let p = lp.peers[from].engine.package(&c).unwrap().unwrap();
        lp.deliver(0, &p).unwrap();
    }
    assert_eq!(newest_read(&lp, 0, d), None, "the admin is locked out");
    let eh = newest_read(&lp, 2, d).unwrap();
    let w = put(&mut lp, 2, d, &REG, &s("under eh"));
    let cur = lp.peers[0].engine.epochs(&d).unwrap().read.current();
    assert!(cur.contains(&eh) && cur.len() == 2);
    let e1 = recovered(&mut lp, d, ps[1]);
    assert!(e1.n() > eh.n());
    assert!(lp.peers[0].engine.epochs(&d).unwrap().read.secret(&eh).is_none(), "the honest epoch is superseded unread");
    spread_sealed(&mut lp);
    for i in [0, 3] {
        assert_eq!(lp.peers[i].engine.epochs(&d).unwrap().read.current(), vec![e1], "peer {i}");
        assert_eq!(newest_read(&lp, i, d), Some(e1), "peer {i}");
    }
    assert!(!lp.peers[2].engine.upkeep_after_pass(&d).unwrap().commits.is_empty(), "the honest writer adds its epoch to the history");
    spread_sealed(&mut lp);
    for i in [0, 3] {
        assert!(lp.peers[i].engine.epochs(&d).unwrap().read.secret(&eh).is_some(), "peer {i} holds the honest epoch by history");
    }
    assert_eq!(lp.peers[0].engine.body_valid(&w, &d, &ak("t:reg.0")), Some(true), "the write under it is held");
    assert!(lp.peers[1].engine.epochs(&d).is_none_or(|e| e.read.reading_secret(&e1).is_none()), "the vandal reads nothing after");
    assert_eq!(sealed_write(&mut lp, 0, d, "after"), BTreeSet::from([2, 3]));
}

// spec/keys.md §13 Rotation duties, spec/keys.md §13 Rotation duties: a vandal rotating twice (the second from its own
// epoch): the re-key lists the second, which supersedes the first.
#[test]
fn vandal_rotating_twice_recovered() {
    let (mut lp, ps, d, e0, rv) = lockout(3, 3, 2);
    spread(&mut lp);
    let e1 = recovered(&mut lp, d, ps[1]);
    assert_eq!(e1.n(), e0.n() + 3);
    spread_sealed(&mut lp);
    for c in &rv {
        assert_eq!(lp.peers[2].engine.body_valid(c, &d, &ak("secrets.0")), Some(true));
    }
    assert_eq!(newest_read(&lp, 2, d), Some(e1));
    assert_eq!(sealed_write(&mut lp, 2, d, "member"), BTreeSet::from([0]));
}

// spec/keys.md §13 Rotation duties, spec/keys.md §1 (concurrent epochs stand): two admins re-key concurrently;
// both list the vandal's epoch and make concurrent epochs with one n; every remaining holder agrees on the
// current epochs and holds them all once a merge or re-seal settles.
#[test]
fn concurrent_rekeys_make_concurrent_epochs() {
    let (mut lp, ps, d, _, _) = lockout(4, 3, 0);
    lp.peers[0].engine.grant(&d, &ps[3], &grant_of(Role::Admin)).unwrap();
    spread(&mut lp);
    lp.peers[1].engine.rotate_boxing_only(&[d], &[Role::Read, Role::Write], &[ps[1]]).unwrap().unwrap();
    spread_sealed_quiet(&mut lp);
    assert_eq!(newest_read(&lp, 3, d), None, "the second admin is locked out too");
    let ev = lp.peers[0].engine.epochs(&d).unwrap().read.current()[0];
    lp.peers[0].engine.lower(&d, &remove(ps[1])).unwrap();
    lp.peers[3].engine.lower(&d, &remove(ps[1])).unwrap();
    let (ea, eb) = (newest_read(&lp, 0, d).unwrap(), newest_read(&lp, 3, d).unwrap());
    assert_ne!(ea, eb);
    assert_eq!((ea.n(), eb.n()), (ev.n() + 1, ev.n() + 1));
    spread_sealed(&mut lp);
    let cur = lp.peers[0].engine.epochs(&d).unwrap().read.current();
    assert!(cur.iter().all(|e| e.n() > ev.n()));
    for i in [0, 2, 3] {
        let e = lp.peers[i].engine.epochs(&d).unwrap();
        assert_eq!(e.read.current(), cur, "peer {i}");
        assert!(cur.iter().all(|x| e.read.secret(x).is_some()), "peer {i}: all held");
    }
    assert_eq!(lp.peers[1].engine.role_on(&d).unwrap(), None);
    assert_eq!(sealed_write(&mut lp, 2, d, "member"), BTreeSet::from([0, 3]));
}

// spec/keys.md §4 (rotating needs only the role to rotate), spec/keys.md §13 Rotation duties: the vandal also holds
// write on `d` through its own thing `t`. Removing `t` rotates over the vandal's epoch but boxes
// the vandal, a writer still; removing the vandal rotates again, and it reads nothing after.
#[test]
fn vandal_with_second_path_recovered() {
    let (mut lp, ps) = people(3);
    let d = thing_of(&mut lp, 0, ps[0]);
    let t = thing_of(&mut lp, 1, ps[1]);
    lp.sealable(1, t);
    lp.peers[1].engine.set_actor(&t, true).unwrap();
    spread(&mut lp);
    for p in [ps[1], ps[2], t] {
        lp.peers[0].engine.grant(&d, &p, &grant_of(Role::Write)).unwrap();
    }
    spread(&mut lp);
    lp.peers[1].engine.rotate_boxing_only(&[d], &[Role::Read, Role::Write], &[ps[1]]).unwrap().unwrap();
    spread_sealed_quiet(&mut lp);
    assert_eq!(newest_read(&lp, 0, d), None, "the admin is locked out");
    let e1 = recovered(&mut lp, d, t);
    spread_sealed(&mut lp);
    assert_eq!(newest_read(&lp, 1, d), Some(e1), "the vandal, a writer still, is boxed");
    let e2 = recovered(&mut lp, d, ps[1]);
    spread_sealed(&mut lp);
    assert_eq!(newest_read(&lp, 2, d), Some(e2));
    assert!(lp.peers[1].engine.epochs(&d).is_none_or(|e| e.read.reading_secret(&e2).is_none()), "the vandal reads nothing after");
    assert_eq!(sealed_write(&mut lp, 2, d, "member"), BTreeSet::from([0]));
}

// spec/keys.md §12 Sealing, spec/keys.md §12 (Holders; Seal): a holder holding
// read on `d` is locked out with the rest; the re-key's rotation seals it again, so the
// holder's mint admin reads the new epoch through it.
#[test]
fn rekey_reseals_holder() {
    let (mut lp, ps) = people(4);
    let t = thing_of(&mut lp, 3, ps[3]);
    lp.peers[3].engine.set_actor(&t, true).unwrap();
    lp.sealable(3, t);
    spread(&mut lp);
    let (d, e0, _) = locked_out(&mut lp, &ps[..3], 0);
    lp.peers[0].engine.grant(&d, &t, &grant_of(Role::Read)).unwrap();
    lp.refer(3, t, d);
    spread(&mut lp);
    assert_eq!(newest_read(&lp, 3, d), Some(e0), "the holder's mint admin reads through it");
    lp.peers[1].engine.rotate_boxing_only(&[d], &[Role::Read, Role::Write], &[ps[1]]).unwrap().unwrap();
    spread_sealed_quiet(&mut lp);
    assert_eq!(newest_read(&lp, 3, d), None, "the holder is locked out too");
    let e1 = recovered(&mut lp, d, ps[1]);
    spread_sealed(&mut lp);
    assert_eq!(newest_read(&lp, 3, d), Some(e1), "sealed to the holder again");
    assert_eq!(sealed_write(&mut lp, 0, d, "after"), BTreeSet::from([2, 3]));
}

// spec/keys.md §13 Rotation duties; spec/overview.md Determinism (validity a function of the held
// set): a member that receives the re-key before the vandal's rotation, one that held the
// rotation first and the admin end on the same current epochs.
#[test]
fn rekey_alike_in_either_order() {
    let (mut lp, ps, d, _, _) = lockout(4, 4, 0);
    let rv = lp.peers[1].engine.rotate_boxing_only(&[d], &[Role::Read, Role::Write], &[ps[1]]).unwrap().unwrap();
    let pv = lp.peers[1].engine.package(&rv).unwrap().unwrap();
    for i in [0, 2] {
        lp.deliver(i, &pv).unwrap();
    }
    assert_eq!(newest_read(&lp, 2, d), None);
    let done = lp.peers[0].engine.lower(&d, &remove(ps[1])).unwrap();
    let pd: Vec<_> = done.commits.iter().map(|c| lp.peers[0].engine.package(c).unwrap().unwrap()).collect();
    for i in [2, 3] {
        for p in &pd {
            lp.deliver(i, p).unwrap();
        }
    }
    lp.deliver(3, &pv).unwrap();
    let cur = lp.peers[0].engine.epochs(&d).unwrap().read.current();
    assert_eq!(cur.len(), 1);
    for i in [2, 3] {
        assert_eq!(lp.peers[i].engine.epochs(&d).unwrap().read.current(), cur, "peer {i}");
        assert_eq!(newest_read(&lp, i, d), Some(cur[0]), "peer {i} holds it");
        assert_eq!(lp.peers[i].engine.body_valid(&rv, &d, &ak("secrets.0")), Some(true), "peer {i}");
    }
}

// spec/keys.md §13 Rotation duties: the vandal's lockout commit also rotates a thing of its own; the
// removal leaves it in place and the re-key does not wait on it.
#[test]
fn lockout_bundled_with_own_rotation_recovered() {
    let (mut lp, ps) = people(3);
    let t = thing_of(&mut lp, 1, ps[1]);
    lp.peers[1].engine.set_actor(&t, true).unwrap();
    // the admin reads the vandal's thing: it judges the rotation's part there
    lp.peers[1].engine.grant(&t, &ps[0], &grant_of(Role::Read)).unwrap();
    let (d, _, _) = locked_out(&mut lp, &ps, 0);
    let rv = lp.peers[1].engine.rotate_boxing_only(&[d, t], &[Role::Read, Role::Write], &[ps[1]]).unwrap().unwrap();
    spread_sealed_quiet(&mut lp);
    assert_eq!(newest_read(&lp, 0, d), None, "the admin is locked out");
    let e1 = recovered(&mut lp, d, ps[1]);
    assert_eq!(lp.peers[0].engine.body_valid(&rv, &d, &ak("secrets.0")), Some(true));
    assert_eq!(lp.peers[0].engine.body_valid(&rv, &t, &ak("secrets.0")), Some(true), "the vandal's own thing keeps it");
    spread_sealed(&mut lp);
    assert_eq!(newest_read(&lp, 2, d), Some(e1));
    assert_eq!(sealed_write(&mut lp, 2, d, "member"), BTreeSet::from([0]));
}

// spec/validity.md §1, spec/keys.md §13 Rotation duties: a vandal rotation racing the removal (made before it, never
// received by the admin) is unlisted, so invalid wherever the removal is held: the re-key's
// epoch stays the only current one.
#[test]
fn racing_vandal_rotation_invalid() {
    let (mut lp, ps, d, _, rv) = lockout(3, 3, 1);
    spread(&mut lp);
    let late = lp.peers[1].engine.rotate_boxing_only(&[d], &[Role::Read, Role::Write], &[ps[1]]).unwrap().unwrap();
    let e1 = recovered(&mut lp, d, ps[1]);
    spread(&mut lp);
    for i in [0, 2] {
        assert_eq!(lp.peers[i].engine.body_valid(&rv[0], &d, &ak("secrets.0")), Some(true), "peer {i}");
        assert_eq!(lp.peers[i].engine.body_valid(&late, &d, &ak("secrets.0")), Some(false), "peer {i}: unlisted");
        assert_eq!(lp.peers[i].engine.epochs(&d).unwrap().read.current(), vec![e1], "peer {i}");
    }
    assert_eq!(newest_read(&lp, 2, d), Some(e1));
}

// spec/keys.md §13 Rotation duties, spec/keys.md §7 (History box): an honest-looking rotation by the
// removed writer that boxed the member but missed the admin. The admin's removal lists it; the
// member's content under it stays valid, the member keeps reading it, and a joiner granted after
// reads it once the member adds that epoch to the re-key epoch's history.
#[test]
fn rotation_missing_admin_recovered() {
    let (mut lp, ps, d, _, _) = lockout(4, 3, 0);
    let rv = lp.peers[1].engine.rotate_boxing_only(&[d], &[Role::Read, Role::Write], &[ps[1], ps[2]]).unwrap().unwrap();
    spread_sealed_quiet(&mut lp);
    let ev = newest_read(&lp, 2, d).unwrap();
    assert_eq!(newest_read(&lp, 0, d), None, "the admin was missed");
    let w = put(&mut lp, 2, d, &REG, &s("under ev"));
    spread_sealed_quiet(&mut lp);
    recovered(&mut lp, d, ps[1]);
    lp.peers[0].engine.grant(&d, &ps[3], &grant_of(Role::Read)).unwrap();
    spread(&mut lp);
    assert_eq!(lp.peers[0].engine.body_valid(&rv, &d, &ak("secrets.0")), Some(true));
    assert_eq!(lp.peers[2].engine.body_valid(&w, &d, &ak("t:reg.0")), Some(true), "the member's content stays valid");
    assert!(lp.peers[2].engine.epochs(&d).unwrap().read.secret(&ev).is_some(), "and readable to it");
    assert!(lp.peers[3].engine.epochs(&d).unwrap().read.reading_secret(&ev).is_none(), "the joiner lacks ev");
    assert!(!lp.peers[2].engine.upkeep_after_pass(&d).unwrap().commits.is_empty(), "the member adds ev to the history");
    spread_sealed(&mut lp);
    assert!(lp.peers[3].engine.epochs(&d).unwrap().read.reading_secret(&ev).is_some(), "the joiner reads ev after the member's add");
}

// spec/keys.md §13 (required rotation; holders), spec/keys.md §5 (Stale), §4 (rotating needs only the role to rotate): the vandal locks `d`, then rotates `t` (on which `d` holds write)
// boxing `d` at its own epoch of `d`. The admin's removal of it from `d` recovers `d`; `t`'s box
// to `d` at the vandal's keyset is then stale, so the admin rotates `t` before encrypting under
// it, lacking its current secret: the member reads both.
#[test]
fn rekey_reaches_thing_below() {
    let (mut lp, ps, d, _, _) = lockout(3, 3, 0);
    let t = thing_of(&mut lp, 0, ps[0]);
    lp.peers[0].engine.set_actor(&d, true).unwrap();
    lp.peers[0].engine.grant(&t, &d, &grant_of(Role::Write)).unwrap();
    lp.refer(0, d, t);
    spread(&mut lp);
    let et = newest_read(&lp, 0, t).unwrap();
    lp.peers[1].engine.rotate_boxing_only(&[d], &[Role::Read, Role::Write], &[ps[1]]).unwrap().unwrap();
    let rt = lp.peers[1].engine.rotate_boxing_only(&[t], &[Role::Read, Role::Write], &[d]).unwrap().unwrap();
    spread_sealed_quiet(&mut lp);
    assert_eq!(lp.peers[0].engine.body_valid(&rt, &t, &ak("secrets.0")), Some(true));
    assert_eq!(newest_read(&lp, 0, t), None, "the admin is locked out of t too");
    let done = lp.peers[0].engine.lower(&d, &remove(ps[1])).unwrap();
    assert_eq!(done.commits.len(), 1, "the removal with d's rotation");
    assert_eq!(newest_read(&lp, 0, t), None, "t is still locked");
    let (done, still) = lp.peers[0].engine.ensure_rotated(&t).unwrap();
    assert_eq!(done.commits.len(), 1, "t's rotation: its box to d is stale");
    assert!(still.is_empty(), "{still:?}");
    let e1 = newest_read(&lp, 0, t).unwrap();
    assert!(e1.n() > et.n() + 1);
    spread_sealed(&mut lp);
    assert_eq!(newest_read(&lp, 2, t), Some(e1), "the member reads t through d");
    assert_eq!(sealed_write(&mut lp, 2, t, "member"), BTreeSet::from([0]));
}

// spec/validity.md §1.7 Frontier, spec/history.md §2: an admin lowerer lists every received commit of the lowered
// writer, whatever its purge-by and whoever's snapshot covers it; each stays valid.
#[test]
fn frontier_lists_covered_deltas_of_every_purge_by() {
    use osis_schema::PurgeBy;
    let reg = ak("t:reg.0");
    for (by, snapper, listed) in [(PurgeBy::Admin, 0, true), (PurgeBy::Writer, 0, true), (PurgeBy::AuthorOrAdmin, 0, true), (PurgeBy::AuthorOrAdmin, 2, true)] {
        let (mut lp, ps, t) = granted(3, &[(1, Role::Write), (2, Role::Write)]);
        let px = ps[1];
        lp.advance(1_000);
        let mut m = Mutation::new();
        m.purge_by(t, &REG, by).unwrap();
        m.set(t, &REG, &s("x's")).unwrap();
        let c = lp.peers[1].commit(m).unwrap().unwrap();
        spread(&mut lp);
        lp.advance(1_000);
        put(&mut lp, 0, t, &REG, &s("new"));
        spread(&mut lp);
        let snap = lp.peers[snapper].engine.snapshot(&t, &reg).unwrap().unwrap();
        spread(&mut lp);
        assert_eq!(lp.peers[0].engine.covered(&snap, &c, &t, &reg).unwrap(), Some(true));
        lp.advance(osis_base::format::MAX_DRIFT_MS + 1_000);
        let x = lp.peers[1].engine.tid();
        let things = BTreeSet::from([t]);
        let scope = osis_engine::LoweringScope { roles: [(x, things.clone())].into(), content: [(x, things)].into() };
        let now = lp.peers[0].engine.wall();
        let f = lp.peers[0].engine.frontier(&scope, now).unwrap();
        assert_eq!(f.commits.contains(&c), listed, "{by:?}");
        if listed {
            lp.peers[0].engine.lower(&t, &Lowering { holder: px, new: None, retain: None }).unwrap();
            assert_eq!(lp.peers[0].engine.body_valid(&c, &t, &reg), Some(true), "{by:?}");
        }
    }
}

// spec/permissions.md §1.3 (mint admin), spec/keys.md §3 Derived and boxed roles; spec/wire.md §3: account 0
// creates O (a chat) with itself as mint admin: its creation commit
// carries `created.0` alone on O, its epochs derived from account 0's until its first grant gives it
// random ones. It grants account 1 admin, accounts 2 and 3 write. Its admins are
// equal: account 1 removes account 0's record grant, stored nowhere. Writer 2 rotates
// O to itself; the remaining admin recovers. O's admin grants on a thing below O through its record
// chain.
#[test]
fn chat_by_record() {
    let (mut lp, ps) = accounts(4);
    let (o, done) = lp.peers[0].engine.create_with_admin(&ps[0]).unwrap();
    lp.hold(o);
    assert_eq!(done.commits.len(), 1);
    let h = lp.peers[0].engine.header(&done.commits[0]).unwrap();
    let aks: BTreeSet<&str> = h.aspects.iter().filter(|a| a.tid == o).map(|a| a.ak.as_str()).collect();
    assert_eq!(aks, BTreeSet::from(["created.0"]), "on O; beside it the account's strong holding it");
    assert_eq!(lp.peers[0].engine.mint_admin(&o), Some(ps[0]));
    assert_eq!(lp.peers[0].engine.role_on(&o).unwrap(), Some(Role::Admin));
    assert!(lp.peers[0].engine.get(&o, &ak("keys.0")).unwrap().is_none(), "epochs derived from A's until its first grant");
    for (p, r) in [(ps[1], Role::Admin), (ps[2], Role::Write), (ps[3], Role::Write)] {
        lp.peers[0].engine.grant(&o, &p, &grant_of(r)).unwrap();
    }
    spread(&mut lp);
    for (i, r) in [Role::Admin, Role::Admin, Role::Write, Role::Write].into_iter().enumerate() {
        assert_eq!(lp.peers[i].engine.role_on(&o).unwrap(), Some(r), "peer {i}");
        assert_eq!(lp.peers[i].engine.roster(&o).get(&ps[0]).map(|e| e.role), Some(Role::Admin), "peer {i}: the record's grant");
    }
    // equal admins: the mint admin is removed like any
    lp.peers[1].engine.lower(&o, &remove(ps[0])).unwrap();
    spread(&mut lp);
    for i in 0..4 {
        assert!(!lp.peers[i].engine.roster(&o).contains_key(&ps[0]), "peer {i}");
    }
    assert_eq!(lp.peers[0].engine.role_on(&o).unwrap(), None);
    assert_eq!(lp.peers[1].engine.role_on(&o).unwrap(), Some(Role::Admin));
    // the record still names account 0: a commit carrying it again gives nothing back
    let rec = lp.peers[0].engine.get(&o, &ak("created.0")).unwrap().and_then(|v| osis_base::CreationRecord::from_value(&v)).unwrap();
    let mut m = Mutation::new();
    m.act_as(ps[0]);
    assert_eq!(m.create(rec.clone()), o);
    m.set(o, &REG, &s("back")).unwrap();
    assert!(lp.peers[0].commit(m).is_err());
    let mut m = Mutation::new();
    m.act_as(ps[0]);
    m.create(rec);
    m.set(o, &ak("t:reg+.0"), &s("back")).unwrap();
    let r = lp.peers[0].engine.write(m);
    assert!(r.is_err(), "{r:?}");
    // writer 2 rotates O to itself. Its epoch, made after account 0's departure, is its
    // readers' to judge, whatever departure the remaining admin knows; with no step run (a
    // stranded admin rotates at its next, spec/keys.md §13), removing writer 2 rotates over it
    // unread
    let e0 = newest_read(&lp, 1, o).unwrap();
    lp.peers[2].engine.rotate_boxing_only(&[o], &[Role::Read, Role::Write], &[ps[2]]).unwrap().unwrap();
    spread_sealed_quiet(&mut lp);
    assert_eq!(newest_read(&lp, 1, o), None, "the vandal's epoch boxes the vandal alone");
    lp.peers[1].engine.lower(&o, &remove(ps[2])).unwrap();
    let e2 = newest_read(&lp, 1, o).unwrap();
    assert_eq!(e2.n(), e0.n() + 2, "rotated above the vandal's epoch, listing it");
    spread_sealed(&mut lp);
    assert_eq!(newest_read(&lp, 3, o), Some(e2));
    assert_eq!(lp.peers[2].engine.role_on(&o).unwrap(), None);
    assert_eq!(sealed_write(&mut lp, 3, o, "member"), BTreeSet::from([1]));
    // a thing minted with admin O, which account 1 holds: O's admin grants on it
    lp.peers[1].engine.hold(osis_base::Strong(o)).unwrap();
    lp.peers[1].engine.set_actor(&o, true).unwrap();
    let t = thing_of(&mut lp, 1, o);
    lp.peers[1].engine.grant(&t, &ps[3], &grant_of(Role::Write)).unwrap();
    spread(&mut lp);
    assert_eq!(lp.peers[3].engine.role_on(&t).unwrap(), Some(Role::Write));
}

// spec/permissions.md §2.1: removing a mint admin's record grant, which no entry holds, resets an
// entry of the removal's own delta: it ends the grant at every node in any arrival order (the
// commits that made the thing and the second admin before it, or the removal first).
#[test]
fn record_grant_removal_any_order() {
    let (mut lp, ps) = people(4);
    let (o, _) = lp.peers[0].engine.create_with_admin(&ps[0]).unwrap();
    lp.hold_at(1, o);
    lp.peers[0].engine.grant(&o, &ps[1], &grant_of(Role::Admin)).unwrap();
    // 2 and 3 read o
    for i in [2, 3] {
        lp.hold_at(i, o);
        lp.peers[0].engine.grant(&o, &ps[i], &grant_of(Role::Read)).unwrap();
    }
    let ids: Vec<CommitId> = lp.peers[0].engine.commit_ids().into_iter().collect();
    send_carried(&mut lp, 0, 1, &ids);
    let before = lp.peers[1].engine.commit_ids();
    lp.peers[1].engine.lower(&o, &remove(ps[0])).unwrap();
    let mut all: Vec<CommitId> = before.to_vec();
    all.extend(lp.peers[1].engine.commit_ids().into_iter().filter(|c| !before.contains(c)));
    let rev: Vec<CommitId> = all.iter().rev().copied().collect();
    send_carried(&mut lp, 1, 2, &all);
    send_carried(&mut lp, 1, 3, &rev);
    send_carried(&mut lp, 1, 3, &rev);
    for i in 1..4 {
        let r = lp.peers[i].engine.roster(&o);
        assert!(!r.contains_key(&ps[0]), "peer {i}: the record grant is gone");
        assert_eq!(r.get(&ps[1]).map(|e| e.role), Some(Role::Admin), "peer {i}");
    }
}

// spec/keys.md §3 Derived and boxed roles, spec/crypto.md §3: a thing with derived epochs (here minted with admin account 0's root D)
// derives from its mint admin; the first grant gives it random epochs first (its rotation
// before the grant, history carrying the derived epochs), and once the mint admin is removed it
// opens nothing written since.
#[test]
fn first_grant_on_a_thing_with_derived_epochs_rotates_first() {
    let (mut lp, ps) = people(3);
    let d = lp.peers[0].engine.tid();
    let (o, _) = lp.peers[0].engine.create_with_admin(&d).unwrap();
    lp.hold(o);
    put(&mut lp, 0, o, &REG, &s("derived"));
    let before = lp.peers[0].engine.commit_ids();
    let done = lp.peers[0].engine.grant(&o, &ps[1], &grant_of(Role::Admin)).unwrap();
    let aks = |c: &CommitId| lp.peers[0].engine.header(c).unwrap().aspects.iter().filter(|a| a.tid == o).map(|a| a.ak.as_str().to_string()).collect::<BTreeSet<String>>();
    let new: Vec<CommitId> = done.commits.iter().filter(|c| !before.contains(c)).copied().collect();
    assert_eq!(new.len(), 2, "the rotation, then the grant");
    assert!(aks(&new[0]).contains("keys.0") && !aks(&new[0]).contains("roles.0"), "given random epochs first");
    assert!(aks(&new[1]).contains("roles.0"));
    spread(&mut lp);
    assert_eq!(lp.peers[1].engine.get(&o, &ak("t:reg.0")).unwrap(), Some(s("derived")), "the grantee reads the derived write");
    lp.peers[1].engine.lower(&o, &remove(d)).unwrap();
    spread_sealed(&mut lp);
    assert_eq!(lp.peers[0].engine.role_on(&o).unwrap(), None);
    assert_eq!(sealed_write(&mut lp, 1, o, "after"), BTreeSet::new(), "the removed mint admin opens nothing new");
}

// ---- The last admin (notes/api.md, The last admin) ----

/// Whether the error is the last-admin refusal for `t`.
fn leaves_no_admin(r: osis_engine::Result<osis_engine::flows::Done>, t: Tid) -> bool {
    matches!(r, Err(osis_engine::Error::LeavesNoAdmin(x)) if x == t)
}

/// `holder`'s grant on `t` lowered to `e`.
fn lower(holder: Tid, e: ct::Grant) -> Lowering {
    Lowering { holder, new: Some(e), retain: None }
}

/// An admin grant ending well after now at peer `i`.
fn timed_admin(lp: &LocalPeer, i: usize) -> ct::Grant {
    ct::Grant { until: Some(osis_base::Time(lp.peers[i].engine.wall().0 + 1_000_000_000)), ..grant_of(Role::Admin) }
}

// notes/api.md (The last admin): every write taking the last untimed admin's grant to
// anything else is refused at its writer, on a thing with random epochs (minted with an account) and
// one with derived epochs (minted with the node thing) alike: a removal (here the admin's own),
// a lowering below admin, an `until` by a lowering or by a grant. Refused, nothing is written.
#[test]
fn the_last_untimed_admin_is_kept() {
    let (mut lp, ps) = people(1);
    let p = ps[0];
    let t = thing_of(&mut lp, 0, p);
    let d = lp.peers[0].engine.tid();
    let (o, _) = lp.peers[0].engine.create_with_admin(&d).unwrap();
    lp.hold(o);
    let before = lp.peers[0].engine.commit_ids().len();
    for (x, a) in [(t, p), (o, d)] {
        let e = &mut lp.peers[0].engine;
        assert!(leaves_no_admin(e.lower(&x, &remove(a)), x), "{x}: a removal");
        assert!(leaves_no_admin(e.lower(&x, &lower(a, grant_of(Role::Write))), x), "{x}: below admin");
        let timed = timed_admin(&lp, 0);
        let e = &mut lp.peers[0].engine;
        assert!(leaves_no_admin(e.lower(&x, &lower(a, timed.clone())), x), "{x}: an until by lowering");
        assert!(leaves_no_admin(e.grant(&x, &a, &timed), x), "{x}: an until by grant");
        assert_eq!(e.roster(&x).get(&a).map(|g| (g.role, g.until)), Some((Role::Admin, None)), "{x}: as it was");
    }
    assert_eq!(lp.peers[0].engine.commit_ids().len(), before, "nothing written");
    assert_eq!(lp.peers[0].engine.get(&o, &ak("keys.0")).unwrap(), None, "epochs still derived");
}

// notes/api.md (The last admin: a timed admin grant is no untimed admin): an admin
// leaving while the other admin's grant has an `until` is refused; with the other's `until`
// dropped, the same leave goes through.
#[test]
fn a_timed_admin_is_no_remaining_admin() {
    let (mut lp, ps) = people(2);
    let t = thing_of(&mut lp, 0, ps[0]);
    let timed = timed_admin(&lp, 0);
    lp.peers[0].engine.grant(&t, &ps[1], &timed).unwrap();
    assert!(leaves_no_admin(lp.peers[0].engine.lower(&t, &remove(ps[0])), t));
    lp.peers[0].engine.grant(&t, &ps[1], &grant_of(Role::Admin)).unwrap();
    lp.peers[0].engine.lower(&t, &remove(ps[0])).unwrap();
    assert_eq!(lp.peers[0].engine.roster(&t).keys().copied().collect::<Vec<_>>(), vec![ps[1]]);
}

// notes/api.md (The last admin), spec/permissions.md §1.6 (With no admin left): asked to, the last admin leaves; the thing then has no admin at
// any node. Its writer still reads and writes it as granted; nobody grants on it or destroys it by
// request.
#[test]
fn leaving_adminless_lets_a_thing_go_adminless() {
    let (mut lp, ps) = people(2);
    let t = thing_of(&mut lp, 0, ps[0]);
    lp.peers[0].engine.grant(&t, &ps[1], &grant_of(Role::Write)).unwrap();
    spread(&mut lp);
    assert!(leaves_no_admin(lp.peers[0].engine.lower(&t, &remove(ps[0])), t), "unasked, refused");
    let done = lp.peers[0].engine.leaving_adminless(|e| e.lower(&t, &remove(ps[0]))).unwrap();
    assert!(!done.commits.is_empty());
    spread(&mut lp);
    for i in 0..2 {
        let e = &lp.peers[i].engine;
        assert_eq!(e.roster(&t).keys().copied().collect::<Vec<_>>(), vec![ps[1]], "peer {i}: the writer alone");
    }
    assert_eq!(lp.peers[0].engine.role_on(&t).unwrap(), None);
    assert_eq!(sealed_write(&mut lp, 1, t, "after"), BTreeSet::new(), "the writer writes; the one who left reads nothing new");
    assert_eq!(lp.peers[1].engine.get(&t, &ak("t:reg.0")).unwrap(), Some(s("after")), "the writer reads it");
    let r = lp.peers[1].engine.grant(&t, &ps[0], &grant_of(Role::Read));
    assert!(matches!(r, Err(osis_engine::Error::Permission { .. })), "nobody grants: {r:?}");
    let e = &mut lp.peers[1].engine;
    let mut m = Mutation::new();
    let now = e.wall();
    m.set(t, &ct::PURGE, &now).unwrap();
    m.purge(osis_commit::PurgeItem::Aspect { tid: t, ak: ct::CREATED.name() });
    assert!(e.commit(m).is_err(), "nobody destroys it by request");
    assert!(!e.destroyed(&t));
}

// notes/api.md (The last admin): asked to, the last admin grant of a thing with derived
// epochs goes; its epochs stay derived, its mint admin's
// node still reads it by derivation, and nobody writes it.
#[test]
fn a_thing_left_adminless_keeps_its_derived_epochs() {
    let (mut lp, _) = people(2);
    let n = lp.peers[0].engine.tid();
    let (o, _) = lp.peers[0].engine.create_with_admin(&n).unwrap();
    lp.hold(o);
    put(&mut lp, 0, o, &REG, &s("v"));
    assert!(leaves_no_admin(lp.peers[0].engine.lower(&o, &remove(n)), o), "unasked, refused");
    lp.peers[0].engine.leaving_adminless(|e| e.lower(&o, &remove(n))).unwrap();
    spread(&mut lp);
    for i in 0..2 {
        assert!(!lp.peers[i].engine.roster(&o).contains_key(&n), "peer {i}");
    }
    assert_eq!(lp.peers[0].engine.get(&o, &ak("keys.0")).unwrap(), None, "epochs still derived");
    assert_eq!(lp.peers[0].engine.get(&o, &ak("t:reg.0")).unwrap(), Some(s("v")), "read by derivation");
    assert_eq!(lp.peers[0].engine.role_on(&o).unwrap(), None);
    let mut m = Mutation::new();
    m.set(o, &REG, &s("w")).unwrap();
    assert!(lp.peers[0].commit(m).is_err(), "nobody writes it");
}

// notes/api.md (The last admin: the writer's check, not a validity rule): two admins
// leave at once, each with the other standing in its own view, so each passes its check; both
// leaves apply everywhere and the thing has no admin. Nothing fails at either node; each still
// reads what it read. Two admins removing each other at once instead leave one (the earlier
// removal applies; the later one's author has no authority then, spec/validity.md §1.3 Passes).
#[test]
fn concurrent_leaves_leave_no_admin() {
    let (mut lp, ps, t) = granted(2, &[(1, Role::Admin)]);
    lp.peers[0].engine.lower(&t, &remove(ps[0])).unwrap();
    lp.peers[1].engine.lower(&t, &remove(ps[1])).unwrap();
    spread(&mut lp);
    for i in 0..2 {
        let e = &mut lp.peers[i].engine;
        assert!(e.roster(&t).values().all(|g| g.role != Role::Admin), "peer {i}: no admin left: {:?}", e.roster(&t));
        assert_eq!(e.role_on(&t).unwrap(), None, "peer {i}");
    }
    let (mut lp, ps, u) = granted(2, &[(1, Role::Admin)]);
    lp.peers[0].engine.lower(&u, &remove(ps[1])).unwrap();
    lp.peers[1].engine.lower(&u, &remove(ps[0])).unwrap();
    spread(&mut lp);
    for i in 0..2 {
        let admins = lp.peers[i].engine.roster(&u).values().filter(|g| g.role == Role::Admin && g.until.is_none()).count();
        assert_eq!(admins, 1, "peer {i}: one admin stands: {:?}", lp.peers[i].engine.roster(&u));
    }
}

// notes/api.md (The last admin), spec/validity.md §1.4 (drops): G's admin Y (granted by P) made Z the
// only untimed admin of T, a thing minted with G, by granting Z and then removing G's record
// grant on T. P removing Y from G audits Y's grant writes, T's included, but P's frontier lists
// every write of Y's it holds, so at P they stand: the removal goes through and T keeps Z.
#[test]
fn a_removal_by_audit_keeps_what_its_writer_holds() {
    let (mut lp, ps) = people(3);
    let (p, y, z) = (ps[0], ps[1], ps[2]);
    let g = actor_of(&mut lp, 0, p);
    lp.peers[0].engine.grant(&g, &y, &grant_of(Role::Admin)).unwrap();
    spread(&mut lp);
    let t = thing_of(&mut lp, 1, g);
    lp.peers[1].engine.grant(&t, &z, &grant_of(Role::Admin)).unwrap();
    lp.peers[1].engine.lower(&t, &remove(g)).unwrap();
    spread(&mut lp);
    assert_eq!(lp.peers[0].engine.roster(&t).keys().copied().collect::<Vec<_>>(), vec![z]);
    lp.peers[0].engine.lower(&g, &remove(y)).unwrap();
    spread(&mut lp);
    for i in 0..3 {
        let r = lp.peers[i].engine.roster(&t);
        assert_eq!(r.get(&z).map(|e| (e.role, e.until)), Some((Role::Admin, None)), "peer {i}: {r:?}");
    }
}

// spec/permissions.md §2.3 (self-removal: authority through the holder does not count): a node of
// account P, the mint admin of a thing, removes P's record grant (another admin
// stays). Its only authority there came through P, so it is a self-removal: no rotation, and
// it applies at every node.
#[test]
fn mint_admin_record_grant_removed_by_its_node() {
    let (mut lp, ps) = people(2);
    let (o, _) = lp.peers[0].engine.create_with_admin(&ps[0]).unwrap();
    lp.hold(o);
    lp.peers[0].engine.grant(&o, &ps[1], &grant_of(Role::Admin)).unwrap();
    spread(&mut lp);
    let done = lp.peers[0].engine.lower(&o, &remove(ps[0])).unwrap();
    assert_eq!(aks_of(&lp, 0, &done.commits[0]), BTreeSet::from(["roles.0".to_string()]), "no rotation");
    spread(&mut lp);
    for i in 0..2 {
        assert!(!lp.peers[i].engine.roster(&o).contains_key(&ps[0]), "peer {i}: P removed");
    }
    assert_eq!(lp.peers[0].engine.role_on(&o).unwrap(), None);
}

// spec/permissions.md §1.6 (mint admin removable), notes/permissions.md, Moving a thing: a move is a grant then a
// removal. T minted in a content commit with admin account A; A grants holder B admin
// on T, then B's admin removes A's record grant: T keeps its tid and content, B's nodes read and
// write it, A's node opens nothing written since (the removal rotated T) and cannot write it.
#[test]
fn move_by_grant_then_remove() {
    let (mut lp, ps) = people(3);
    let (a, b) = (ps[0], ps[1]);
    let t = thing_of(&mut lp, 0, a);
    lp.peers[0].engine.grant(&t, &b, &grant_of(Role::Admin)).unwrap();
    spread(&mut lp);
    assert_eq!(lp.peers[1].engine.role_on(&t).unwrap(), Some(Role::Admin));
    assert_eq!(sealed_write(&mut lp, 0, t, "shared"), BTreeSet::from([1]));
    let done = lp.peers[1].engine.lower(&t, &remove(a)).unwrap();
    assert!(aks_of(&lp, 1, &done.commits[0]).contains("secrets.0"), "an explicit lowering: T rotated");
    spread_sealed(&mut lp);
    for i in 0..2 {
        assert_eq!(lp.peers[i].engine.roster(&t).get(&a), None, "peer {i}: A's record grant is gone");
        assert_eq!(lp.peers[i].engine.roster(&t).get(&b).map(|e| e.role), Some(Role::Admin), "peer {i}");
    }
    assert_eq!(lp.peers[0].engine.role_on(&t).unwrap(), None);
    assert_eq!(lp.peers[1].engine.get_typed(&t, &REG).unwrap(), Some(s("shared")), "the content stays under the same tid");
    assert_eq!(sealed_write(&mut lp, 1, t, "moved"), BTreeSet::new(), "A's node opens nothing new");
    let mut m = Mutation::new();
    m.set(t, &REG, &s("mine")).unwrap();
    assert!(lp.peers[0].commit(m).is_err(), "A's node cannot write it");
    // B's admin grants A write back: A's node reads again, as any holder
    lp.peers[1].engine.grant(&t, &a, &grant_of(Role::Write)).unwrap();
    spread(&mut lp);
    assert_eq!(lp.peers[0].engine.role_on(&t).unwrap(), Some(Role::Write));
    assert_eq!(sealed_write(&mut lp, 1, t, "shared"), BTreeSet::from([0]));
}

// spec/history.md §8: a request names earlier deltas: one stamped before the named commit, as a
// removed admin's backdated request would be, drops nothing and shows no purge.
#[test]
fn a_purge_stamped_before_the_named_commit_names_nothing() {
    let (mut lp, _, t) = granted(3, &[(1, Role::Admin), (2, Role::Write)]);
    let k = osis_base::Ak::new("t:reg.0").unwrap();
    lp.peers[2].clock.advance(10_000);
    let c = put(&mut lp, 2, t, &REG, &s("kept"));
    let mut m = Mutation::new();
    m.purge(lp.peers[2].engine.purge_item(&c, t, k.clone()).unwrap());
    m.set(t, &REG, &s("forged")).unwrap();
    let p = lp.peers[1].commit(m).unwrap().unwrap();
    assert!(lp.peers[1].engine.header(&p).unwrap().ts < lp.peers[2].engine.header(&c).unwrap().ts);
    spread(&mut lp);
    for i in 0..3 {
        let e = &mut lp.peers[i].engine;
        assert!(e.body_not_dropped(&c, &t, &k), "peer {i}");
        assert!(e.purged_on(&t, &k).unwrap().is_empty(), "peer {i}");
    }
}


// spec/keys.md §1 (Concurrent epochs stand): two nodes of one account rotating at once make
// concurrent epochs of the thing; nothing rotates for them (they share an author: both rotating
// for them would make more on every round, without end), so it ends quiet with both current alike.
#[test]
fn concurrent_epochs_by_two_siblings_end_quiet() {
    let (mut lp, _) = account_two_nodes();
    let mut more = net(2, 1);
    lp.peers.append(&mut more.peers);
    let (x, y) = (lp.peers[2].engine.tid(), lp.peers[3].engine.tid());
    spread(&mut lp);
    let p = lp.peers[0].engine.settings_thing().unwrap().unwrap();
    let t = thing_of(&mut lp, 0, p);
    lp.peers[0].engine.grant(&t, &x, &grant_of(Role::Read)).unwrap();
    lp.peers[0].engine.grant(&t, &y, &grant_of(Role::Read)).unwrap();
    spread(&mut lp);
    lp.peers[0].engine.lower(&t, &Lowering { holder: x, new: None, retain: None }).unwrap();
    lp.peers[1].engine.lower(&t, &Lowering { holder: y, new: None, retain: None }).unwrap();
    spread(&mut lp);
    let mut made = Vec::new();
    for _ in 0..8 {
        let mut n = 0;
        for i in 0..2 {
            // what is due at once, then what a complete pass's end decides
            n += lp.peers[i].engine.ensure_rotated(&t).unwrap().0.commits.len();
            n += lp.peers[i].engine.upkeep_after_pass(&t).unwrap().commits.len();
        }
        made.push(n);
        spread(&mut lp);
    }
    assert_eq!(made[5..], [0, 0, 0], "quiet: {made:?}");
    let cur = |lp: &LocalPeer, i: usize| lp.peers[i].engine.epochs(&t).unwrap().read.current();
    assert_eq!(cur(&lp, 0).len(), 2, "the concurrent epochs stand");
    assert_eq!(cur(&lp, 0), cur(&lp, 1));
}

// spec/sync-set.md §2 (The node's role: a grant counts where the node holds its thing): a node handed
// D's grant to it, and D's commits, before it holds D takes D's read secrets once a strong of its
// reaches D, as a node that held D first does (the engine's index check, at its end, compares it
// with its store opened afresh).
#[test]
fn a_strong_after_the_grant_arrived_enters() {
    let mut lp = net(1, 0);
    let a = lp.peers[0].engine.tid();
    let mut m = Mutation::new();
    let d = lp.peers[0].engine.new_thing(&mut m, a);
    lp.peers[0].commit(m).unwrap().unwrap();
    lp.hold(d);
    let mut p = osis_engine::local_peer::Peer::new(4, T0).unwrap();
    lp.meet(0, &mut p).unwrap();
    set_grant(&mut lp.peers[0].engine, d, p.engine.tid(), Some(grant(Role::Read)), None);
    // what D's unit carries: its record blobs, then its commits
    let unit = osis_engine::local_peer::Synced::from([(osis_engine::sync::Unit::thing(d), osis_engine::sync::Holding::Read)]);
    p.engine.learn_records(lp.peers[0].engine.sent_records(&unit).unwrap()).unwrap();
    for pk in lp.packages_of(0, &d).unwrap() {
        p.engine.ingest(&pk.bytes, pk.blobs.clone()).unwrap();
    }
    assert!(!p.engine.epochs(&d).is_some_and(|e| e.read.holds_for_role()), "not held: D's grants count for nothing here");
    p.engine.hold(osis_base::Strong(d)).unwrap();
    assert!(p.engine.epochs(&d).is_some_and(|e| e.read.holds_any()), "held: D's read secret taken");
}
