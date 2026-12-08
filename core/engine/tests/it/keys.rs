#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! Established epochs at the engine level (spec/keys.md §9 Established and current).

use crate::common;
use common::*;
use osis_base::{Role, Tid, Value};
use osis_crdt::{Op, PathOp, PathSeg};
use osis_crypto::SeededRng;
use osis_keys::{Names, Provenance, Recipient, Rotation, rotate};
use osis_engine::Mutation;
use osis_engine::local_peer::LocalPeer;
use osis_schema::RawKey;
use osis_schema::Codec;
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

fn rcpt(lp: &mut LocalPeer, i: usize, role: Role) -> Recipient {
    let e = &mut lp.peers[i].engine;
    let holder = e.tid();
    e.recipient_for(&holder, role).unwrap()
}

/// Node 0 grants node 1 read on `a`: its boxes then give node 1 `a`'s secrets
/// (spec/keys.md §15 Lost access: a node holds no secret of a thing it cannot read).
fn read_by_1(lp: &mut LocalPeer, a: Tid) {
    let b = lp.peers[1].engine.tid();
    lp.peers[0].engine.grant(&a, &b, &grant(Role::Read)).unwrap();
}

/// A read rotation of `a` from node 0's view, written as one role commit naming `names`.
fn rotation_commit(lp: &mut LocalPeer, a: Tid, seed: u64, roles: BTreeSet<Role>, names: &Names) -> (osis_base::CommitId, Rotation) {
    let holders = [rcpt(lp, 0, Role::Admin), rcpt(lp, 1, Role::Read)];
    rotation_commit_to(lp, a, seed, roles, &holders, names)
}

/// A rotation of `a` from node 0's view boxing `holders`.
fn rotation_commit_to(lp: &mut LocalPeer, a: Tid, seed: u64, roles: BTreeSet<Role>, holders: &[Recipient], names: &Names) -> (osis_base::CommitId, Rotation) {
    let e = &mut lp.peers[0].engine;
    let view = e.epochs(&a).unwrap();
    let state = e.get(&a, &ak("secrets.0")).unwrap().map(|v| ct::SECRETS.decode(&v).unwrap()).unwrap_or_default();
    let r = rotate(&a, &roles, &view, &state, holders, names, &mut SeededRng::from_u64(seed)).unwrap();
    let mut m = Mutation::new();
    for (k, b) in &r.secrets.boxes {
        m.op(a, &ct::SECRETS, PathOp { path: vec![PathSeg::Field(0), PathSeg::Key(k.to_value())], op: Op::Set(b.to_value()) }).unwrap();
    }
    for k in &r.secrets.removed {
        m.op(a, &ct::SECRETS, PathOp { path: vec![PathSeg::Field(0)], op: Op::Remove(k.to_value()) }).unwrap();
    }
    for (k, h) in &r.secrets.history {
        m.op(a, &ct::SECRETS, PathOp { path: vec![PathSeg::Field(1), PathSeg::Key(k.to_value())], op: Op::Set(Value::Bytes(h.clone())) }).unwrap();
    }
    for (role, ks) in &r.keys.keysets {
        let f = osis_keys::aspects::keyset_field(*role);
        m.op(a, &ct::KEYS, PathOp { path: vec![PathSeg::Field(f)], op: Op::Replace(Some(ks.clone()).to_value()) }).unwrap();
    }
    (e.commit(m).unwrap().unwrap(), r)
}

// spec/keys.md §6 (names): a rotation commit naming a commit the node does not hold yet (here
// the rotation before it) is not current (nor established) at a node holding its secret until
// that commit is applied; establishment is recomputed after a restart.
#[test]
fn rotation_out_of_order() {
    let mut lp = net(2, 0);
    lp.sync_all().unwrap();
    let a = new_thing(&mut lp, 0);
    read_by_1(&mut lp, a);
    // read alone: c2 lists the delete keys the grant's keysets place, which node 1 holds without c1
    let (c1, r1) = rotation_commit(&mut lp, a, 1, BTreeSet::from([Role::Read]), &Names::default());
    let e1 = r1.rotated.iter().find(|x| x.role == Role::Read).unwrap().epoch;
    let v0 = lp.peers[0].engine.epochs(&a).unwrap();
    assert!(v0.read.is_established(&e1), "{:?}", v0.read);
    let h1 = lp.peers[0].engine.header(&c1).unwrap();
    let key = osis_keys::Key { ts: h1.ts.to_u64(), node: h1.signer, commit: c1 };
    // a void name: met once its commit is applied (it writes no grant, so nothing applies)
    let names = Names { list: [osis_keys::Name::void(key, a)].into(), ..Names::default() };
    let (c2, r2) = rotation_commit(&mut lp, a, 2, BTreeSet::from([Role::Read]), &names);
    let e2 = r2.rotated[0].epoch;
    assert_eq!(lp.peers[0].engine.epochs(&a).unwrap().read.current(), vec![e2]);
    // node 1: the thing, then e2's commit before e1's
    let pks = lp.packages_for(0, 1).unwrap();
    for p in pks.iter().filter(|p| p.id != c1 && p.id != c2) {
        let _ = lp.deliver(1, p);
    }
    let p2 = pks.iter().find(|p| p.id == c2).unwrap().clone();
    let p1 = pks.iter().find(|p| p.id == c1).unwrap().clone();
    lp.deliver(1, &p2).unwrap();
    let v = lp.peers[1].engine.epochs(&a).unwrap();
    assert!(v.read.secret(&e2).is_some());
    assert!(!v.read.is_established(&e2));
    assert!(!v.read.current().contains(&e2));
    lp.deliver(1, &p1).unwrap();
    let v = lp.peers[1].engine.epochs(&a).unwrap();
    assert_eq!(v.read.provenance(&e1), Some(Provenance::Rotated));
    assert_eq!(v.read.provenance(&e2), Some(Provenance::Rotated));
    assert_eq!(v.read.current(), vec![e2]);
    lp.peers[1].restart(810).unwrap();
    assert_eq!(lp.peers[1].engine.epochs(&a).unwrap().read.current(), vec![e2]);
}

// spec/keys.md §7 History: a node boxed at the newest epoch only opens the earlier ones through the
// history boxes the thing's `secrets.0` already holds (written by rotations that did not box it):
// the delta's box, then the chain of held history entries, without reading every box.
#[test]
fn history_chain_from_state() {
    let mut lp = net(2, 0);
    lp.sync_all().unwrap();
    let a = new_thing(&mut lp, 0);
    read_by_1(&mut lp, a);
    let roles = BTreeSet::from([Role::Read]);
    let only0 = [rcpt(&mut lp, 0, Role::Admin)];
    // a thing given random epochs gets all three roles' secrets (spec/crypto.md §3); then two read rotations
    rotation_commit_to(&mut lp, a, 9, BTreeSet::from(Role::ALL), &only0, &Names::default());
    let (_, r1) = rotation_commit_to(&mut lp, a, 1, roles.clone(), &only0, &Names::default());
    let (_, r2) = rotation_commit_to(&mut lp, a, 2, roles.clone(), &only0, &Names::default());
    sync(&mut lp, 0, 1);
    let (e1, e2) = (r1.rotated[0].epoch, r2.rotated[0].epoch);
    assert!(lp.peers[1].engine.epochs(&a).is_none_or(|v| v.read.secret(&e2).is_none()), "not boxed yet");
    // node 1's box at e2 alone: no history entry in the delta
    let e = &mut lp.peers[0].engine;
    let view = e.epochs(&a).unwrap();
    let state = e.get(&a, &ak("secrets.0")).unwrap().map(|v| ct::SECRETS.decode(&v).unwrap()).unwrap();
    let hist = osis_keys::history_boxes(&a, &view, &state, &osis_keys::Alts::default(), &osis_keys::AllHeld);
    let w = osis_keys::box_holder(&a, &view, &hist, &rcpt(&mut lp, 1, Role::Read), &roles, &mut SeededRng::from_u64(0)).unwrap().unwrap();
    let mut m = Mutation::new();
    for (k, b) in &w.boxes {
        m.op(a, &ct::SECRETS, PathOp { path: vec![PathSeg::Field(0), PathSeg::Key(k.to_value())], op: Op::Set(b.to_value()) }).unwrap();
    }
    lp.peers[0].engine.commit(m).unwrap().unwrap();
    sync(&mut lp, 0, 1);
    let v1 = lp.peers[1].engine.epochs(&a).unwrap();
    assert!(v1.read.secret(&e2).is_some(), "the box");
    assert!(v1.read.secret(&e1).is_some(), "e2's history box, held in state");
    assert_eq!(v1.read.secret(&e1), lp.peers[0].engine.epochs(&a).unwrap().read.secret(&e1));
}

// spec/keys.md §1 Epochs and keysets, spec/keys.md §1 (a thing minted with a key: its secrets the key holder's,
// held by the minting store, boxed to nobody): a node thing's minting boxes nobody, its node holds
// its secrets established, and another node holding every commit of it holds none of them. A
// thing the node mints with admin N derives from those secrets, and a box N's node writes to N
// is symmetric under them.
#[test]
fn a_node_things_secrets_are_its_nodes_alone() {
    let mut lp = net(2, 0);
    lp.sync_all().unwrap();
    let n0 = lp.peers[0].engine.tid();
    // `secrets.0` field 0, its boxes: never written
    let Some(Value::Map(s)) = lp.peers[0].engine.get(&n0, &ak("secrets.0")).unwrap() else { panic!("N's secrets.0") };
    assert!(s.get(&Value::Int(0)).is_none_or(|b| matches!(b, Value::Map(m) if m.is_empty())), "its minting boxes nobody");
    assert!(matches!(s.get(&Value::Int(1)), Some(Value::Map(h)) if h.len() == 4), "a history box per role");
    let e0 = lp.peers[0].engine.epochs(&n0).unwrap();
    for r in osis_keys::ROLES {
        assert!(e0.role(r).newest_held().is_some(), "{r:?}: its node holds it, established");
    }
    let t = new_thing(&mut lp, 0);
    // node 1 reads t, whose commits N0 signs: N0's minting reaches it as their evidence
    read_by_1(&mut lp, t);
    lp.hold(t);
    lp.sync_all().unwrap();
    assert!(lp.peers[1].engine.core.created(&n0).is_some(), "node 1 holds N0's record");
    assert!(!lp.peers[1].engine.epochs(&n0).is_some_and(|e| e.holds_any()), "another node holds none of N's secrets");
    assert!(lp.peers[0].engine.epochs(&t).is_some_and(|e| e.read.holds_any()), "a thing minted with N derives from them");
    let r = lp.peers[0].engine.recipient_for(&n0, Role::Read).unwrap();
    assert!(r.keys.own.contains_key(&Role::Read), "its own node boxes it symmetrically");
}

// spec/links.md §1 Link, spec/crypto.md §3, spec/sync-store.md §3: a link key's first secrets
// are its seed's: its published read keyset is the one the seed derives.
#[test]
fn a_link_keys_keysets_are_its_seeds() {
    let mut lp = net(1, 0);
    let me = lp.peers[0].engine.tid();
    let target = new_thing(&mut lp, 0);
    let spec = osis_engine::flows::LinkSpec { target, role: Role::Read, until: None, peers: Vec::new(), single_use: false };
    let (link, _, _) = lp.peers[0].engine.create_link(&me, &spec).unwrap();
    let l = osis_engine::identity::Identity::link_key(link.seed.clone(), link.k);
    let rec = lp.peers[0].engine.get_typed(&l.tid(), &ct::CREATED).unwrap().unwrap();
    assert_eq!((rec.link_key_of(), rec.key().map(|k| k.0)), (Some(link.k), Some(l.signing().verifying_key().to_bytes())), "its record names K and holds its key");
    let keys = lp.peers[0].engine.get_typed(&l.tid(), &ct::KEYS).unwrap().unwrap();
    let Some(ct::KemKey::X25519MlKem768(published)) = keys.read.unwrap().kem_key else { panic!("a link key publishes its KEM key") };
    assert_eq!(published, l.link_read().unwrap().kem().public().as_bytes().to_vec(), "its read keyset is the seed's");
    let seeded = l.link_epochs().unwrap();
    for r in osis_keys::ROLES {
        assert!(seeded.role(r).newest_held().is_some(), "{r:?}: the seed gives it");
    }
}

// spec/crypto.md §3, spec/keys.md §4 Boxes: a link key taken up (a link's L) opens every box reachable from it,
// however deep the chain of holders (each box opens with the secrets of the holder below
// it). Tids descend along the chain, so a bare sweep over things in tid order opens one level per sweep.
#[test]
fn link_key_opens_deep_holder_chain() {
    let mut lp = net(2, 0);
    lp.sync_all().unwrap();
    let mut chain: Vec<Tid> = (0..12).map(|_| new_thing(&mut lp, 0)).collect();
    chain.sort_by(|a, b| b.cmp(a));
    let read = grant(Role::Read);
    for w in chain.windows(2) {
        // each holder refers to what it holds: the reader finds the chain by references
        lp.grant_through(0, w[1], w[0], &read);
    }
    let sharer = crate::common::new_actor_thing(&mut lp, 0);
    let spec = osis_engine::flows::LinkSpec { target: chain[0], role: Role::Read, until: None, peers: Vec::new(), single_use: false };
    let (link, _, _) = lp.peers[0].engine.create_link(&sharer, &spec).unwrap();
    sync(&mut lp, 0, 1);
    let held = |lp: &LocalPeer, t: &Tid| lp.peers[1].engine.epochs(t).is_some_and(|e| e.read.holds_any());
    assert!(chain.iter().all(|t| !held(&lp, t)), "nothing opens before the key");
    // followed: K's grants count where the node syncs K (spec/sync-set.md §2 The node's role)
    lp.peers[1].engine.follow_link(&link).unwrap();
    lp.peers[1].engine.hold_link_key(link.seed.clone(), link.k).unwrap();
    assert!(held(&lp, &link.k), "K, boxed to L");
    // the chain's references, content it now reads
    sync(&mut lp, 0, 1);
    let missing: Vec<usize> = (0..chain.len()).filter(|i| !held(&lp, &chain[*i])).collect();
    assert!(missing.is_empty(), "levels left unopened: {missing:?}");
}

// spec/commits.md §4, spec/keys.md §9 Established and current: a syncer holding only a rotation's `secrets.0` part
// applies the role commit; the `keys.0` part joining later establishes the epoch as a
// whole arrival does (a certificate copy of some parts may come first).
#[test]
fn late_keys_part_establishes_rotation() {
    let mut lp = net(2, 0);
    lp.sync_all().unwrap();
    let a = new_thing(&mut lp, 0);
    // by the flow: `a` is given random epochs and its unit (spec/sync-store.md §2), whose
    // steps the hand-written rotations list their delete keys from
    read_by_1(&mut lp, a);
    let (_, r1) = rotation_commit(&mut lp, a, 1, BTreeSet::from(Role::ALL), &Names::default());
    let e1 = r1.rotated.iter().find(|x| x.role == Role::Read).unwrap().epoch;
    let (c2, r2) = rotation_commit(&mut lp, a, 2, BTreeSet::from([Role::Read]), &Names::default());
    let e2 = r2.rotated[0].epoch;
    let pks = lp.packages_for(0, 1).unwrap();
    for p in pks.iter().filter(|p| p.id != c2) {
        let _ = lp.deliver(1, p);
    }
    assert!(lp.peers[1].engine.epochs(&a).unwrap().read.is_established(&e1));
    let p2 = pks.iter().find(|p| p.id == c2).unwrap().clone();
    let h = lp.peers[0].engine.header(&c2).unwrap();
    let mut only = osis_commit::CommitBlob::decode(&p2.bytes).unwrap();
    only.parts.retain(|p| h.aspects[p.ai].ak.as_str() == "secrets.0");
    assert!(!only.parts.is_empty());
    let mut first = p2.clone();
    first.bytes = only.encode();
    assert!(matches!(lp.deliver(1, &first).unwrap(), osis_engine::Ingested::Applied(_)), "a held part of a role commit applies");
    lp.deliver(1, &p2).unwrap();
    let v = lp.peers[1].engine.epochs(&a).unwrap();
    assert!(v.read.is_established(&e2), "{:?}", v.read);
    assert_eq!(v.read.current(), vec![e2]);
}
