//! Role commits between nodes: what a store and a node with an actor's permissions unit alone take of them
//! (spec/sync-store.md §3, §6, spec/sync-judgement.md §2). What is judged by them: osis-engine's tests.

use crate::harness::bent::{hold, make};
use crate::harness::history::{Gives, three, value_ak, world_of};
use crate::harness::lies::Lie;
use crate::harness::{World, grant};
use osis_base::{Actor, BlobId, CommitId, PurgeBy, Role, Tid, Value};
use osis_crypto::{KeyActor, Secret32};
use osis_engine::Mutation;
use osis_engine::flows::Lowering;
use osis_engine::sync::Unit;
use osis_schema::core_types::Grant;

/// The blobs of `c` that node `i` has entries of under `s`.
fn blobs(w: &mut World, i: usize, s: &Unit, c: &CommitId) -> Vec<BlobId> {
    let all = w.store(i).entries(s).unwrap();
    all.into_iter().map(|e| e.blob).filter(|b| w.engine(i).blob_commit(b) == Some(*c)).collect()
}

/// M, an actor of node 0's that reads T; node 1, which reads T by a grant of its own and has M's permissions unit alone;
/// node 2, which keeps M in a blind store.
fn held_three_ways() -> (World, Tid) {
    let mut w = world_of(0, 3, 3);
    w.cap = crate::harness::WIDE_CAP;
    let (m, t) = (make(&mut w, 0, true), make(&mut w, 0, false));
    w.grants(0, t, m, &grant(Role::Read)).unwrap();
    let [reader, store] = [1, 2].map(|i| w.node(i).account.unwrap());
    w.told(0, t, reader, &grant(Role::Read)).unwrap();
    w.told(0, m, store, &grant(Role::Sync)).unwrap();
    w.run();
    hold(&mut w, 1, t);
    hold(&mut w, 2, m);
    w.run();
    assert!(!w.engine(1).closure_holds(&m) && w.engine(1).syncs_permissions(&m));
    assert!(w.store(2).holding(&Unit::kept(m)).is_some());
    (w, m)
}

/// The blobs commit `c` links, as node 0 holds it.
fn links(w: &mut World, c: &CommitId) -> Vec<BlobId> {
    w.engine(0).package(c).unwrap().unwrap().blobs.iter().map(|x| x.0).collect()
}

/// Whether node `i` has an entry of `b` under a unit of `m`.
fn has(w: &World, i: usize, m: Tid, b: &BlobId) -> bool {
    [Unit::permissions(m), Unit::kept(m), Unit::thing(m)].iter().any(|s| w.store(i).entry(s, b).unwrap().is_some())
}

// spec/sync-store.md §3 Taken on their own signature, spec/sync-judgement.md §2 Linked blobs: the pages of a grant part
// and the pieces of a list go with their role commit, unstamped, to a node with the permissions unit alone and to a blind
// store.
#[test]
fn a_role_commit_brings_its_pages_and_its_list() {
    let (mut w, m) = held_three_ways();
    let keys: Vec<KeyActor> = (0..60).map(|n| KeyActor::from_seed(&Secret32::from_bytes([100 + n; 32]))).collect();
    let grants: Vec<_> = keys.iter().map(|k| (Actor::Key(k.id()), Some(Grant { keys: Some(k.keys().clone()), ..grant(Role::Sync) }))).collect();
    let paged = w.write(0, |e| e.sign_role(&m, None, &grants, &[])).unwrap().unwrap();
    w.run();
    let members: Vec<Actor> = grants.into_iter().map(|g| g.0).collect();
    let list: Vec<CommitId> = (0..5_000u32).map(|n| CommitId(osis_base::hash::hash(&n.to_be_bytes()))).collect();
    let listed = w.write(0, |e| e.sign_role(&m, Some(&list), &[(members[0], None)], &[])).unwrap().unwrap();
    w.run();
    assert!(!w.engine(0).header_list_blobs(&listed).unwrap().is_empty(), "the list goes by link");
    assert!(!links(&mut w, &paged).is_empty(), "the grants go in pages");
    for i in [1, 2] {
        let e = w.engine(i);
        assert!(e.holds_commit(&paged) && e.holds_commit(&listed) && e.pending().is_empty(), "node {i}");
        let roster = e.roster(&m);
        assert!(!roster.contains_key(&members[0]) && members[1..].iter().all(|a| roster.contains_key(a)), "node {i}");
    }
}

// spec/sync-store.md §3 Taken on their own signature: node 1, which knows M's tid and has no role on it, logs in M's permissions
// unit what nobody here can read: a wrap of a suite to come, and bytes under one of today's. Neither M's holder nor
// the blind store keeps or passes on either. A role commit a build cannot read is as never received by each of the
// three, and taken once a newer one starts.
#[test]
fn what_nobody_can_read_enters_no_permissions_unit() {
    let (mut w, m) = held_three_ways();
    let s = Unit::permissions(m);
    let mut rng = osis_crypto::SeededRng::from_u64(0);
    let junk: Vec<BlobId> = [99, 1].into_iter().map(|suite| {
        let prefix = osis_blob::Prefix::new([suite; 16], None).unwrap();
        let (key, bytes) = osis_blob::frame(&prefix, b"junk", &mut rng).unwrap();
        let mut wrap = osis_crypto::open_wrap(&key, 0);
        wrap[0] = suite;
        let blob = osis_blob::blob_id(&bytes);
        let e = osis_sync::types::Entry { blob, wrap: osis_blob::Wrap::Open(wrap), stamp: None, class: osis_blob::Class::Durable, expires: None, own: true };
        assert_eq!(w.store(1).clone().log(&s, e, Some(bytes)).unwrap(), osis_proto::Code::OK);
        blob
    }).collect();
    w.write(1, |_| ());
    w.run();
    for b in &junk {
        assert!(has(&w, 1, m, b), "control: node 1 shows it");
        assert_eq!([0, 2].map(|i| has(&w, i, m, b)), [false; 2]);
    }
    let k = KeyActor::from_seed(&Secret32::from_bytes([8; 32]));
    [1, 2].into_iter().for_each(|i| w.partition(0, i));
    let c = w.write(0, |e| e.sign_role(&m, None, &[(Actor::Key(k.id()), Some(Grant { keys: Some(k.keys().clone()), ..grant(Role::Sync) }))], &[])).unwrap().unwrap();
    w.run();
    let made = w.engine(0).commit_blobs(&c).unwrap().to_vec();
    for i in [1, 2] {
        w.engine(i).core.faults.open_fault = made.iter().copied().collect();
    }
    w.heal();
    [1, 2].into_iter().for_each(|i| w.rejoin(0, i));
    w.run();
    let taken = |w: &mut World, i: usize| (!blobs(w, i, &s, &c).is_empty(), w.engine(i).holds_commit(&c));
    assert_eq!([1, 2].map(|i| taken(&mut w, i)), [(false, false); 2]);
    for i in [1, 2] {
        w.power_off(i);
        w.power_on(i);
        w.engine(i).core.faults.open_fault.clear();
    }
    w.run();
    assert_eq!([1, 2].map(|i| taken(&mut w, i)), [(true, true); 2]);
}

// spec/sync-compaction.md §1 Freed links, spec/sync-store.md §6 Delete: the pages of a key's boxes leave every node once
// the key is spent, a node with the permissions unit alone and a blind store by their own judgement: nobody asks a store
// to delete what goes with a role commit.
#[test]
#[ignore = "issues/stale-role-entries-while-wants-unanswered.md"]
fn repro_the_pages_of_spent_keys_leave_every_node() {
    let small = osis_crdt::PageParams { target: 1_700, cut: osis_base::ChunkParams { min: 256, max: 1_500, mask_bits: 9 }, ..osis_crdt::PageParams::FORMAT };
    let _small = osis_crdt::PageParams::set_test(Some(small));
    let (mut w, m) = held_three_ways();
    let me = w.node(0).account.unwrap();
    let readers: Vec<Tid> = w.write(0, |e| {
        let mut b = Mutation::new();
        let ts = (0..30).map(|_| e.new_actor_in(&mut b, me)).collect();
        e.commit(b).unwrap();
        ts
    });
    let grants: Vec<_> = readers.iter().map(|t| (Actor::Thing(*t), Some(grant(Role::Read)))).collect();
    w.write(0, |e| e.sign_role(&m, None, &grants, &[])).unwrap().unwrap();
    w.run();
    let rotates = |w: &mut World| {
        let before = w.engine(0).commit_ids();
        w.write(0, |e| e.rotate_now(&m)).unwrap();
        let c = *w.engine(0).commit_ids().iter().find(|c| !before.contains(c)).unwrap();
        w.run();
        c
    };
    let first = rotates(&mut w);
    let pages = links(&mut w, &first);
    assert!(!pages.is_empty(), "the boxes go in pages");
    // the names of its boxes page too, which alone the permissions unit has
    let at = [0, 1, 2].map(|i| pages.iter().filter(|b| has(&w, i, m, b)).count());
    assert!(at[0] == pages.len() && at[2] == pages.len() && at[1] > 0, "{at:?} of {}", pages.len());
    rotates(&mut w);
    for i in 0..3 {
        assert!(!pages.iter().any(|b| has(&w, i, m, b)), "node {i}");
    }
}

// promise: only-writers-add
// spec/sync-store.md §6 Taking an entry, spec/history.md §11: a purge request is no role commit but where it destroys its
// thing. Bob (node 2), whom Alice lowered to read, brings the store that holds the lowering one with content beside it, under
// his own stamp, or with its key in the clear as if it were a role commit: neither is taken.
#[test]
fn a_purge_request_is_content_to_a_store() {
    // alone, or beside so much that its header's list goes by link
    for (open, many) in [(false, 0u32), (true, 0), (true, 3_000)] {
        let (mut w, t, _) = three(Gives::Writes, 2);
        let s = Unit::kept(t);
        let old = w.write(2, |e| {
            let mut m = Mutation::new();
            m.set(t, &value_ak(), &Value::Str("old".into())).unwrap().purge_by(t, &value_ak(), PurgeBy::AuthorOrAdmin).unwrap();
            e.commit(m).unwrap().unwrap()
        });
        w.run();
        w.partition(0, 2);
        w.partition(1, 2);
        let bob = w.node(2).account.unwrap();
        w.write(0, |e| e.lower(&t, &Lowering { actor: bob.into(), new: Some(grant(Role::Read)), retain: None })).unwrap();
        w.run();
        w.power_off(0);
        let c = w.write(2, |e| {
            let mut m = Mutation::new();
            m.set(t, &value_ak(), &Value::Str("junk".into())).unwrap();
            m.purge_commit(old, t, value_ak());
            for n in 0..many {
                m.set(t, &osis_base::Ak::new(format!("u:a{n}.0")).unwrap(), &Value::Int(1)).unwrap();
            }
            e.commit(m).unwrap().unwrap()
        });
        w.run();
        let own = blobs(&mut w, 2, &s, &c);
        assert!(!own.is_empty(), "Bob has it for the store");
        w.lies(2, if open { &[Lie::Unhearing, Lie::Bares] } else { &[Lie::Unhearing] });
        w.rejoin(1, 2);
        for _ in 0..300 {
            w.step_or_wake();
            assert!(!w.engine(1).pends(&c) && w.store(1).entries(&s).unwrap().iter().all(|e| !own.contains(&e.blob)), "open: {open}, many: {many}");
        }
        assert!(!w.engine(1).holds_commit(&c));
        assert!(w.engine(1).blob_commit(&own[0]).is_none());
    }
}

// spec/sync-store.md §6 Delete, spec/keys.md §9 What goes: a store strips the spent keys of a role commit by its own
// judgement, as each reader does by its own encryption, and is left with one blob of it; what it dropped so, a peer that
// still shows it does not bring again.
#[test]
fn a_store_keeps_one_blob_of_a_role_commit_whose_keys_are_spent() {
    let (mut w, t, _) = three(Gives::Reads, 2);
    let s = Unit::kept(t);
    let before = w.engine(0).commit_ids();
    w.write(0, |e| e.rotate_now(&t)).unwrap();
    let first = *w.engine(0).commit_ids().iter().find(|c| !before.contains(c)).unwrap();
    w.run();
    let whole = blobs(&mut w, 1, &s, &first);
    assert_eq!(whole.len(), 1);
    // node 2 hears of no later key, and then of all from the store alone
    w.partition(0, 2);
    w.partition(1, 2);
    for _ in 0..2 {
        w.write(0, |e| e.rotate_now(&t)).unwrap();
        w.run();
    }
    let left = blobs(&mut w, 1, &s, &first);
    assert!(left.len() == 1 && left != whole, "its key went: {left:?}");
    w.power_off(0);
    w.net.count_fetched = true;
    w.net.fetched.clear();
    w.rejoin(1, 2);
    w.run();
    assert_eq!(blobs(&mut w, 1, &s, &first), left);
    assert!(!w.net.fetched.get(&(2, 1)).is_some_and(|m| m.contains_key(&whole[0])), "nor asked for");
    assert!(w.engine(2).opens_key(&t));
    w.power_on(0);
    w.rejoin(0, 2);
    w.run();
    assert_eq!(blobs(&mut w, 1, &s, &first).len(), 1);
}
