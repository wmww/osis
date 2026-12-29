//! Role commits and key units between nodes: what a store and a reader take of them (spec/sync-store.md §3, §6,
//! spec/sync-judgement.md §2). What is judged by them: osis-engine's tests.

use crate::harness::history::{Gives, three, value_ak, world_of};
use crate::harness::lies::Lie;
use crate::harness::{World, grant, hold, make};
use osis_base::{BlobId, CommitId, PurgeBy, Role, Tid, Value};
use osis_engine::Mutation;
use osis_engine::flows::Lowering;
use osis_engine::sync::Unit;

/// The blobs of `c` that node `i` has entries of under `s`.
fn blobs(w: &mut World, i: usize, s: &Unit, c: &CommitId) -> Vec<BlobId> {
    let all = w.store(i).entries(s).unwrap();
    all.into_iter().map(|e| e.blob).filter(|b| w.engine(i).blob_commit(b) == Some(*c)).collect()
}

/// T of node 0's, which node 1 reads and node 2 keeps in a blind store.
fn held_three_ways() -> (World, Tid) {
    let mut w = world_of(0, 3, 3);
    w.cap = crate::harness::WIDE_CAP;
    let t = make(&mut w, 0);
    for (i, role) in [(1, Role::Read), (2, Role::Sync)] {
        let a = w.node(i).account.unwrap().actor;
        w.told(0, t, a, &grant(role)).unwrap();
        w.run();
        hold(&mut w, i, t);
    }
    w.run();
    assert!(w.engine(1).closure_holds(&t) && w.store(2).holding(&Unit::Kept(t)).is_some());
    (w, t)
}

/// Whether node `i` has an entry of `b` under a unit of `t`.
fn has(w: &World, i: usize, t: Tid, b: &BlobId) -> bool {
    [Unit::Kept(t), Unit::Thing(t), Unit::Keys(t)].iter().any(|s| w.store(i).entry(s, b).unwrap().is_some())
}

// spec/sync-store.md §3 Taken on their own signature, spec/sync-judgement.md §2 Linked blobs: the pages of a grant part
// and the pieces of a list go with their role commit, unstamped, to a reader and to a blind store.
#[test]
fn a_role_commit_brings_its_pages_and_its_list() {
    let (mut w, m) = held_three_ways();
    let grants: Vec<_> = (1..=254).map(|n| (Tid::from_bytes([n; 24]), Some(grant(Role::Sync)))).collect();
    let paged = w.write(0, |e| e.sign_role(&m, None, &grants, &[])).unwrap().unwrap();
    w.run();
    let members: Vec<Tid> = grants.into_iter().map(|g| g.0).collect();
    let list: Vec<CommitId> = (0..5_000u32).map(|n| CommitId(osis_base::hash::hash(&n.to_be_bytes()))).collect();
    let listed = w.write(0, |e| e.sign_role(&m, Some(&list), &[(members[0], None)], &[])).unwrap().unwrap();
    w.run();
    assert!(!w.engine(0).header_list_blobs(&listed).unwrap().is_empty(), "the list goes by link");
    for i in [1, 2] {
        let e = w.engine(i);
        assert!(e.holds_commit(&paged) && e.holds_commit(&listed) && e.pending().is_empty(), "node {i}");
        let grants = e.grants(&m);
        assert!(!grants.contains_key(&members[0]) && members[1..].iter().all(|a| grants.contains_key(a)), "node {i}");
    }
}

// spec/sync-store.md §3 Taken on their own signature: node 1 logs in the key unit of node 0's actor what nobody here can
// read: a wrap of a suite to come, and bytes under one of today's. Neither the actor's own node nor the blind store keeps
// or passes on either. A role commit a build cannot read is as never received by reader and store, and taken once a newer
// one starts.
#[test]
fn what_nobody_can_read_enters_no_key_unit() {
    let (mut w, t) = held_three_ways();
    let m = w.node(0).account.unwrap().actor;
    let s = Unit::Keys(m);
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
    [1, 2].into_iter().for_each(|i| w.partition(0, i));
    let c = w.write(0, |e| e.sign_role(&t, None, &[(Tid::from_bytes([8; 24]), Some(grant(Role::Sync)))], &[])).unwrap().unwrap();
    w.run();
    let made = w.engine(0).commit_blobs(&c).unwrap().to_vec();
    for i in [1, 2] {
        w.engine(i).core.faults.open_fault = made.iter().copied().collect();
    }
    w.heal();
    [1, 2].into_iter().for_each(|i| w.rejoin(0, i));
    w.run();
    let taken = |w: &mut World, i: usize| ([Unit::Thing(t), Unit::Kept(t)].iter().any(|s| !blobs(w, i, s, &c).is_empty()), w.engine(i).holds_commit(&c));
    assert_eq!([1, 2].map(|i| taken(&mut w, i)), [(false, false); 2]);
    for i in [1, 2] {
        w.power_off(i);
        w.power_on(i);
        w.engine(i).core.faults.open_fault.clear();
    }
    w.run();
    assert_eq!([1, 2].map(|i| taken(&mut w, i)), [(true, true); 2]);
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
        let s = Unit::Kept(t);
        let old = w.write(2, |e| {
            let mut m = Mutation::new();
            m.set(t, &value_ak(), &Value::Str("old".into())).unwrap().purge_by(t, &value_ak(), PurgeBy::AuthorOrAdmin).unwrap();
            e.commit(m).unwrap().unwrap()
        });
        w.run();
        w.partition(0, 2);
        w.partition(1, 2);
        let bob = w.node(2).account.unwrap().actor;
        w.write(0, |e| e.lower(&t, &Lowering { actor: bob, new: Some(grant(Role::Read)), retain: None })).unwrap();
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
    let s = Unit::Kept(t);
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
